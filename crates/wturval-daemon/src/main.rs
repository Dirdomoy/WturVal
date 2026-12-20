mod idle;
mod input;
mod ipc;
mod media;
mod tray;
mod window;

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use wturval_core::buttons::{ButtonActionEvent, ButtonTracker};
use wturval_core::config::{Action, AppConfig, LcdConfig, LcdTheme, OutputMode};
use wturval_core::device::{Button, SPACEMOUSE_ENTERPRISE};
use wturval_core::hid::{HidController, HidEvent};
use wturval_core::lcd::{encode_frame_packets, image_to_bgr565_stretched, LcdDevice};
use wturval_core::lcd_render::{
    cells_from_layer, hud_status_from_profile, render_grid_with_cfg_at, render_text_widget,
    CellView, HudStatus, WidgetLine,
};
use wturval_core::pipeline::{AxisPipeline, AxisValues};

use crate::idle::{media_kind, IdleManager, IdlePhase, IdleTransition, MediaKind};
use crate::input::InputEmulator;
use crate::ipc::{spawn_ipc_server, AxesBroadcaster, DaemonStatusSnapshot, IpcCommand};
use crate::media::MediaPlayer;

#[derive(Parser)]
#[command(name = "wturval-daemon", about = "Background daemon for WturVal SpaceMouse Enterprise")]
struct Cli {
    /// Path to TOML configuration file (created with starter profiles if missing)
    #[arg(long)]
    config: Option<PathBuf>,
    /// Local HTTP IPC / LCD Widget API port
    #[arg(long, default_value_t = 38413)]
    ipc_port: u16,
    /// Run without system tray icon (foreground console mode)
    #[arg(long)]
    no_tray: bool,
}

fn default_config_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("WturVal").join("config.toml");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("wturval")
            .join("config.toml");
    }
    PathBuf::from("wturval-config.toml")
}

#[derive(Debug, Clone)]
enum DisplayOverride {
    None,
    TextWidget {
        title: String,
        lines: Vec<WidgetLine>,
    },
    Screensaver(PathBuf),
}

enum LcdJobKind {
    RenderGrid {
        status: HudStatus,
        cells: Box<[CellView; 12]>,
        lcd_cfg: LcdConfig,
        soft_brightness: f32,
        wave_phase: f32,
    },
    RenderWidget {
        title: String,
        lines: Vec<WidgetLine>,
        soft_brightness: f32,
    },
    RenderImage {
        path: PathBuf,
        soft_brightness: f32,
    },
    SendBitmap(Vec<u16>),
}

struct LcdJob {
    kind: LcdJobKind,
    urgent: bool,
}

impl LcdJob {
    fn into_packets(self) -> Option<EncodedFrame> {
        let urgent = self.urgent;
        let bmp = match self.kind {
            LcdJobKind::RenderGrid {
                status,
                cells,
                lcd_cfg,
                soft_brightness,
                wave_phase,
            } => render_grid_with_cfg_at(&status, &cells, &lcd_cfg, soft_brightness, wave_phase).ok(),
            LcdJobKind::RenderWidget {
                title,
                lines,
                soft_brightness,
            } => render_text_widget(&title, &lines, soft_brightness).ok(),
            LcdJobKind::RenderImage {
                path,
                soft_brightness,
            } => image_to_bgr565_stretched(&path, soft_brightness).ok(),
            LcdJobKind::SendBitmap(bmp) => Some(bmp),
        }?;
        let packets = encode_frame_packets(&bmp).ok()?;
        Some(EncodedFrame { packets, urgent })
    }
}

struct EncodedFrame {
    packets: Vec<Vec<u8>>,
    urgent: bool,
}

/// Performs CPU-only rendering and raw-deflate encoding on a background thread.
/// All USB transfers (MI_00 LCD and MI_01 HID) remain strictly serialized on `run_daemon_loop`.
struct LcdEncoder {
    in_slot: Arc<(Mutex<Option<LcdJob>>, Condvar)>,
    out_slot: Arc<Mutex<Option<EncodedFrame>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl LcdEncoder {
    fn spawn(shutdown: Arc<AtomicBool>) -> Self {
        let in_slot: Arc<(Mutex<Option<LcdJob>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let out_slot: Arc<Mutex<Option<EncodedFrame>>> = Arc::new(Mutex::new(None));
        let in_bg = Arc::clone(&in_slot);
        let out_bg = Arc::clone(&out_slot);

        let handle = thread::spawn(move || loop {
            let job = {
                let (lock, cv) = &*in_bg;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                while guard.is_none() && !shutdown.load(Ordering::Relaxed) {
                    guard = match cv.wait_timeout(guard, Duration::from_millis(100)) {
                        Ok((g, _)) => g,
                        Err(_) => return,
                    };
                }
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                guard.take()
            };

            let Some(job) = job else {
                continue;
            };
            if let Some(frame) = job.into_packets() {
                if let Ok(mut out) = out_bg.lock() {
                    let keep_existing_urgent = out.as_ref().is_some_and(|e| e.urgent) && !frame.urgent;
                    if !keep_existing_urgent {
                        *out = Some(frame);
                    }
                }
            }
        });

        Self {
            in_slot,
            out_slot,
            handle: Some(handle),
        }
    }

    fn submit(&self, job: LcdJob) {
        let (lock, cv) = &*self.in_slot;
        if let Ok(mut guard) = lock.lock() {
            let keep_existing_urgent = guard.as_ref().is_some_and(|j| j.urgent) && !job.urgent;
            if !keep_existing_urgent {
                *guard = Some(job);
                cv.notify_one();
            }
        }
    }

    fn take_ready(&self, allow_urgent: bool, allow_non_urgent: bool) -> Option<EncodedFrame> {
        let mut guard = self.out_slot.lock().ok()?;
        let is_urgent = guard.as_ref()?.urgent;
        if is_urgent && !allow_urgent {
            return None;
        }
        if !is_urgent && !allow_non_urgent {
            return None;
        }
        guard.take()
    }

    fn clear_pending(&self) {
        if let Ok(mut g) = self.in_slot.0.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.out_slot.lock() {
            *g = None;
        }
    }

    fn shutdown(mut self) {
        self.in_slot.1.notify_all();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

struct DaemonState {
    config_path: PathBuf,
    cfg: AppConfig,
    active_process: Option<String>,
    profile_idx: usize,
    layer_idx: usize,
    lock_rotation: bool,
    lock_translation: bool,
    dominant_axis: bool,
    speed_step: usize,
    led_on: bool,
    soft_brightness: f32,
    display_override: DisplayOverride,
    last_axes: [f32; 6],
    short_mask: u32,
    long_mask: u32,
    pressed_mask: u32,
    pressed_buttons: Vec<String>,
    applied_hw_brightness: Option<u8>,
    applied_led_mask: Option<u8>,
    urgent_since: Option<Instant>,
    hid_gap_avg_ms: f32,
    hid_gap_max_ms: f32,
    hid_burst_max: u16,
    lcd_send_ms: f32,
    lcd_packet_bytes: u32,
}

impl DaemonState {
    fn new(config_path: PathBuf, cfg: AppConfig) -> Self {
        let soft = cfg.lcd.soft_brightness.clamp(0.05, 1.0);
        Self {
            config_path,
            cfg,
            active_process: None,
            profile_idx: 0,
            layer_idx: 0,
            lock_rotation: false,
            lock_translation: false,
            dominant_axis: false,
            speed_step: 1, // [0.5, 1.0, 1.5, 2.0]
            led_on: true,
            soft_brightness: soft,
            display_override: DisplayOverride::None,
            last_axes: [0.0; 6],
            short_mask: 0,
            long_mask: 0,
            pressed_mask: 0,
            pressed_buttons: Vec::new(),
            applied_hw_brightness: None,
            applied_led_mask: None,
            urgent_since: None,
            hid_gap_avg_ms: 0.0,
            hid_gap_max_ms: 0.0,
            hid_burst_max: 0,
            lcd_send_ms: 0.0,
            lcd_packet_bytes: 0,
        }
    }

    fn is_gui_focused(&self) -> bool {
        self.active_process
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("wturval-gui.exe"))
    }

    fn speed_multiplier(&self) -> f32 {
        const STEPS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];
        STEPS[self.speed_step % STEPS.len()]
    }

    fn profile_mut_and_layer(&self) -> (&wturval_core::config::ProfileConfig, &wturval_core::config::LayerConfig) {
        let profile = &self.cfg.profiles[self.profile_idx.min(self.cfg.profiles.len() - 1)];
        let layer_idx = self.layer_idx.min(profile.layers.len().saturating_sub(1));
        (profile, &profile.layers[layer_idx])
    }

    fn effective_axis_cfg(&self) -> wturval_core::pipeline::AxisConfig {
        let (profile, _) = self.profile_mut_and_layer();
        let mut axis = profile.axis.clone();
        axis.lock_rotation |= self.lock_rotation;
        axis.lock_translation |= self.lock_translation;
        axis.dominant_axis |= self.dominant_axis;
        axis.global_speed *= self.speed_multiplier();
        axis
    }

    fn switch_profile_for_process(&mut self, proc_name: Option<&str>) -> bool {
        let matched_name = self.cfg.match_profile(proc_name).name.clone();
        let new_idx = self
            .cfg
            .profiles
            .iter()
            .position(|p| p.name == matched_name)
            .unwrap_or(0);
        if new_idx != self.profile_idx {
            self.profile_idx = new_idx;
            self.layer_idx = 0;
            return true;
        }
        false
    }

    fn hw_backlight_percent(&self, sleeping: bool) -> u8 {
        if sleeping {
            0
        } else if self.cfg.lcd.use_hw_pwm {
            self.cfg.lcd.hw_brightness.min(100)
        } else {
            100
        }
    }

    fn build_lcd_job(&self, wave_phase: f32, urgent: bool) -> LcdJob {
        let kind = match &self.display_override {
            DisplayOverride::TextWidget { title, lines } => LcdJobKind::RenderWidget {
                title: title.clone(),
                lines: lines.clone(),
                soft_brightness: self.soft_brightness,
            },
            DisplayOverride::Screensaver(path) => LcdJobKind::RenderImage {
                path: path.clone(),
                soft_brightness: self.soft_brightness,
            },
            DisplayOverride::None => {
                let (profile, layer) = self.profile_mut_and_layer();
                let mut status = hud_status_from_profile(profile, self.layer_idx, self.led_on);
                let eff = self.effective_axis_cfg();
                status.lock_rotation = eff.lock_rotation;
                status.lock_translation = eff.lock_translation;
                status.dominant_axis = eff.dominant_axis;
                status.speed_label = format!("{:.1}x", eff.global_speed);
                let cells = Box::new(cells_from_layer(layer));
                LcdJobKind::RenderGrid {
                    status,
                    cells,
                    lcd_cfg: self.cfg.lcd.clone(),
                    soft_brightness: self.soft_brightness,
                    wave_phase,
                }
            }
        };
        LcdJob { kind, urgent }
    }
}

fn sync_snapshot(
    snap: &Arc<Mutex<DaemonStatusSnapshot>>,
    state: &DaemonState,
    hid_connected: bool,
    lcd_connected: bool,
    idle_phase: IdlePhase,
) {
    if let Ok(mut g) = snap.lock() {
        let (profile, layer) = state.profile_mut_and_layer();
        let eff = state.effective_axis_cfg();
        g.hid_connected = hid_connected;
        g.lcd_connected = lcd_connected;
        g.active_process = state.active_process.clone();
        g.profile_name = profile.name.clone();
        g.layer_name = layer.name.clone();
        g.layer_index = state.layer_idx;
        g.lock_rotation = eff.lock_rotation;
        g.lock_translation = eff.lock_translation;
        g.dominant_axis = eff.dominant_axis;
        g.led_on = state.led_on;
        g.soft_brightness = state.soft_brightness;
        g.idle_phase = format!("{idle_phase:?}");
        g.last_axes = state.last_axes;
        g.pressed_buttons = state.pressed_buttons.clone();
        g.hid_gap_avg_ms = state.hid_gap_avg_ms;
        g.hid_gap_max_ms = state.hid_gap_max_ms;
        g.hid_burst_max = state.hid_burst_max;
        g.lcd_send_ms = state.lcd_send_ms;
        g.lcd_packet_bytes = state.lcd_packet_bytes;
    }
}

fn send_udp_6dof(sock: &UdpSocket, port: u16, axes: AxisValues) {
    let mut pkt = [0u8; 28];
    pkt[0..4].copy_from_slice(b"WTV1");
    for (i, val) in axes.as_array().into_iter().enumerate() {
        let off = 4 + i * 4;
        pkt[off..off + 4].copy_from_slice(&val.to_le_bytes());
    }
    let _ = sock.send_to(&pkt, ("127.0.0.1", port));
}

fn pressed_buttons_from_mask(mask: u32) -> Vec<String> {
    if mask == 0 {
        return Vec::new();
    }
    Button::ALL
        .iter()
        .filter(|&&b| ((mask >> b.bit_index()) & 1) != 0)
        .filter_map(|&b| {
            serde_json::to_value(b)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
        })
        .collect()
}

fn apply_lcd_frame(
    state: &mut DaemonState,
    hid: Option<&HidController>,
    encoder: &LcdEncoder,
    sleeping: bool,
    wave_phase: f32,
) {
    let want_b = state.hw_backlight_percent(sleeping);
    let want_led = if sleeping && state.cfg.lcd.idle_turn_off_led {
        0x00
    } else if state.led_on {
        0x01
    } else {
        0x00
    };
    if let Some(h) = hid {
        // Avoid redundant synchronous MI_01 writes while overlapped ReadFile is pending.
        if state.applied_hw_brightness != Some(want_b) && h.set_lcd_brightness(want_b).is_ok() {
            state.applied_hw_brightness = Some(want_b);
        }
        if state.applied_led_mask != Some(want_led) && h.set_led(want_led).is_ok() {
            state.applied_led_mask = Some(want_led);
        }
    }
    if sleeping {
        return;
    }
    if state.urgent_since.is_none() {
        state.urgent_since = Some(Instant::now());
    }
    encoder.submit(state.build_lcd_job(wave_phase, true));
}

fn handle_action(
    action: &Action,
    state: &mut DaemonState,
    input: &InputEmulator,
    hid: Option<&HidController>,
    encoder: &LcdEncoder,
    wave_phase: f32,
) {
    match action {
        Action::None => {}
        Action::NextLayer => {
            let len = state.profile_mut_and_layer().0.layers.len().max(1);
            state.layer_idx = (state.layer_idx + 1) % len;
            state.display_override = DisplayOverride::None;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::SwitchLayer { index } => {
            let len = state.profile_mut_and_layer().0.layers.len().max(1);
            state.layer_idx = (*index).min(len - 1);
            state.display_override = DisplayOverride::None;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::ToggleLockRotation => {
            state.lock_rotation = !state.lock_rotation;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::ToggleLockTranslation => {
            state.lock_translation = !state.lock_translation;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::ToggleDominantAxis => {
            state.dominant_axis = !state.dominant_axis;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::ToggleLed => {
            state.led_on = !state.led_on;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::CycleSpeed => {
            state.speed_step = (state.speed_step + 1) % 4;
            apply_lcd_frame(state, hid, encoder, false, wave_phase);
        }
        Action::OpenConfig => {
            tray::launch_configurator_or_config(&state.config_path);
        }
        other => input.execute_action(other),
    }
}

/// Drains queued HID reports after a blocking read, preserving every non-motion event
/// (buttons) in order and keeping only the latest 6DoF motion sample so the 64-report
/// Windows HID FIFO never builds up motion lag. Also returns the count of motion samples seen.
fn drain_hid_burst<F>(
    first: HidEvent,
    max_extra: usize,
    mut read_nonblocking: F,
) -> (Vec<HidEvent>, usize, Option<anyhow::Error>)
where
    F: FnMut() -> Result<Option<HidEvent>>,
{
    let mut out = Vec::new();
    let mut latest_motion: Option<HidEvent> = None;
    let mut motion_count = 0usize;
    let mut push = |ev: HidEvent| {
        if matches!(ev, HidEvent::Motion { .. }) {
            motion_count += 1;
            latest_motion = Some(ev);
        } else {
            out.push(ev);
        }
    };
    push(first);
    let mut disconnect_err = None;
    for _ in 0..max_extra {
        match read_nonblocking() {
            Ok(Some(ev)) => push(ev),
            Ok(None) => break,
            Err(e) => {
                disconnect_err = Some(e);
                break;
            }
        }
    }
    if let Some(motion) = latest_motion {
        out.push(motion);
    }
    (out, motion_count, disconnect_err)
}

fn run_daemon_loop(
    config_path: PathBuf,
    cfg: AppConfig,
    snapshot: Arc<Mutex<DaemonStatusSnapshot>>,
    axes_bus: AxesBroadcaster,
    rx: Receiver<IpcCommand>,
    shutdown: Arc<AtomicBool>,
) -> Result<()> {
    let udp = UdpSocket::bind("127.0.0.1:0")?;
    configure_realtime_worker_thread();
    let mut state = DaemonState::new(config_path, cfg);
    let pipeline = AxisPipeline::new();
    let mut tracker = ButtonTracker::new(state.cfg.long_press_ms);
    let mut input = InputEmulator::new();
    let mut idle_mgr = IdleManager::new(Instant::now(), &state.cfg.screensaver);

    let mut hid: Option<HidController> = None;
    let mut lcd: Option<LcdDevice> = None;
    let mut last_lcd_err: Option<Instant> = None;
    let encoder = LcdEncoder::spawn(Arc::clone(&shutdown));
    let mut last_reconnect = Instant::now() - Duration::from_secs(5);
    let mut last_window_poll = Instant::now() - Duration::from_secs(1);
    let mut last_motion_step = Instant::now();
    let mut last_nonzero_motion = Instant::now() - Duration::from_secs(5);
    let mut last_input_activity = Instant::now() - Duration::from_secs(5);
    let mut last_active_motion_rx: Option<Instant> = None;
    let mut hid_gap_max_at = Instant::now();
    let mut hid_burst_max_at = Instant::now();
    let mut last_snapshot_sync = Instant::now() - Duration::from_secs(1);
    let mut snapshot_dirty = true;
    let mut motion_snapshot_pending = false;
    let mut wave_phase = 0.0f32;
    let mut last_wave_tick = Instant::now();
    let mut media_player: Option<MediaPlayer> = None;

    println!(
        "wturval-daemon started (config: {})",
        state.config_path.display()
    );

    while !shutdown.load(Ordering::Relaxed) {
        let now = Instant::now();

        // 1. Connect / reconnect USB HID & LCD
        if hid.is_none() && last_reconnect.elapsed() >= Duration::from_secs(1) {
            last_reconnect = now;
            if let Ok(h) = HidController::open(&SPACEMOUSE_ENTERPRISE) {
                println!("[HID] Connected.");
                lcd = LcdDevice::open(&SPACEMOUSE_ENTERPRISE).ok();
                last_lcd_err = None;
                state.applied_hw_brightness = None;
                state.applied_led_mask = None;
                apply_lcd_frame(&mut state, Some(&h), &encoder, false, wave_phase);
                hid = Some(h);
                snapshot_dirty = true;
            }
        }

        // 2. Process IPC / tray commands
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                IpcCommand::ShowTextWidget { title, lines } => {
                    media_player = None;
                    state.display_override = DisplayOverride::TextWidget { title, lines };
                    apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                    snapshot_dirty = true;
                }
                IpcCommand::ClearWidget => {
                    media_player = None;
                    state.display_override = DisplayOverride::None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                    snapshot_dirty = true;
                }
                IpcCommand::ReloadConfig => {
                    if let Ok(new_cfg) = AppConfig::load_or_create(&state.config_path) {
                        tracker.set_long_press_ms(new_cfg.long_press_ms);
                        idle_mgr.reload_slides(&new_cfg.screensaver);
                        if let DisplayOverride::Screensaver(ref active_path) = state.display_override {
                            if !new_cfg.screensaver.enabled || !idle_mgr.contains_slide(active_path) {
                                media_player = None;
                                state.display_override = DisplayOverride::None;
                                idle_mgr.clear_screensaver();
                            }
                        }
                        state.soft_brightness = new_cfg.lcd.soft_brightness.clamp(0.05, 1.0);
                        state.cfg = new_cfg;
                        state.switch_profile_for_process(state.active_process.as_deref().map(|s| s.to_string()).as_deref());
                        if media_player.is_none() {
                            apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                        }
                        snapshot_dirty = true;
                    }
                }
                IpcCommand::ToggleLed => {
                    state.led_on = !state.led_on;
                    apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                    snapshot_dirty = true;
                }
                IpcCommand::NextLayer => {
                    media_player = None;
                    let len = state.profile_mut_and_layer().0.layers.len().max(1);
                    state.layer_idx = (state.layer_idx + 1) % len;
                    state.display_override = DisplayOverride::None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                    snapshot_dirty = true;
                }
                IpcCommand::SetSoftBrightness(val) => {
                    state.soft_brightness = val.clamp(0.05, 1.0);
                    if media_player.is_none() {
                        apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                    }
                    snapshot_dirty = true;
                }
                IpcCommand::Shutdown => {
                    media_player = None;
                    shutdown.store(true, Ordering::Relaxed);
                }
            }
        }

        // 3. Poll foreground window every 30ms; ignore transient NULL HWNDs mid-Alt-Tab.
        if last_window_poll.elapsed() >= Duration::from_millis(30) {
            last_window_poll = now;
            if let Some(proc_name) = window::active_process_name() {
                if state.active_process.as_deref() != Some(proc_name.as_str()) {
                    state.active_process = Some(proc_name.clone());
                    snapshot_dirty = true;
                    if state.switch_profile_for_process(Some(&proc_name)) {
                        input.reset_scroll();
                        if matches!(state.display_override, DisplayOverride::None)
                            && idle_mgr.phase() == IdlePhase::Active
                        {
                            apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                        }
                    }
                }
            }
        }

        // 4. Read HID events
        if let Some(ref h) = hid {
            match h.read_event_timeout(4) {
                Ok(Some(first_ev)) => {
                    let (events, motion_count, disconnect_err) =
                        drain_hid_burst(first_ev, 128, || h.read_event_timeout(0));
                    if motion_count > 0 {
                        let count_u16 = motion_count.min(u16::MAX as usize) as u16;
                        if count_u16 > state.hid_burst_max
                            || hid_burst_max_at.elapsed() >= Duration::from_secs(3)
                        {
                            state.hid_burst_max = count_u16;
                            hid_burst_max_at = Instant::now();
                        }
                    }
                    for ev in events {
                        let mut user_active = false;
                        match &ev {
                            HidEvent::Motion {
                                tx,
                                ty,
                                tz,
                                rx,
                                ry,
                                rz,
                            } => {
                                let eff = state.effective_axis_cfg();
                                let axes = pipeline.process(
                                    [*tx, *ty, *tz, *rx, *ry, *rz],
                                    &eff,
                                    SPACEMOUSE_ENTERPRISE.axis_range,
                                );
                                let arr = axes.as_array();
                                state.last_axes = arr;
                                axes_bus.publish(arr, state.pressed_mask);
                                motion_snapshot_pending = true;
                                let t = Instant::now();
                                if !axes.is_zero() {
                                    user_active = true;
                                    if let Some(prev) = last_active_motion_rx {
                                        let gap_ms = prev.elapsed().as_secs_f32() * 1000.0;
                                        if gap_ms < 200.0 {
                                            state.hid_gap_avg_ms = if state.hid_gap_avg_ms <= 0.0 {
                                                gap_ms
                                            } else {
                                                state.hid_gap_avg_ms * 0.85 + gap_ms * 0.15
                                            };
                                            if gap_ms > state.hid_gap_max_ms
                                                || hid_gap_max_at.elapsed() >= Duration::from_secs(3)
                                            {
                                                state.hid_gap_max_ms = gap_ms;
                                                hid_gap_max_at = t;
                                            }
                                        }
                                    }
                                    last_active_motion_rx = Some(t);
                                    last_nonzero_motion = t;
                                    last_input_activity = t;
                                } else {
                                    last_active_motion_rx = None;
                                }
                                let dt = last_motion_step.elapsed().as_secs_f32();
                                last_motion_step = t;
                                let gui_focused = state.is_gui_focused();
                                let profile = state.profile_mut_and_layer().0;
                                match profile.output_mode {
                                    OutputMode::Native3d => {
                                        let port = profile.effective_udp_port(state.cfg.udp_port);
                                        send_udp_6dof(&udp, port, axes);
                                    }
                                    OutputMode::Emulate2d => {
                                        if !gui_focused {
                                            input.emit_2d_motion(axes, dt);
                                        }
                                    }
                                    OutputMode::Disabled => {}
                                }
                            }
                            HidEvent::ButtonShort { codes, .. } => {
                                state.short_mask = Button::mask_from_codes(codes);
                                state.pressed_mask = state.short_mask | state.long_mask;
                                axes_bus.publish(state.last_axes, state.pressed_mask);
                                state.pressed_buttons = pressed_buttons_from_mask(state.pressed_mask);
                                last_input_activity = Instant::now();
                                snapshot_dirty = true;
                                user_active = true;
                            }
                            HidEvent::ButtonLong { codes, .. } => {
                                state.long_mask = Button::mask_from_codes(codes);
                                state.pressed_mask = state.short_mask | state.long_mask;
                                axes_bus.publish(state.last_axes, state.pressed_mask);
                                state.pressed_buttons = pressed_buttons_from_mask(state.pressed_mask);
                                last_input_activity = Instant::now();
                                snapshot_dirty = true;
                                user_active = true;
                            }
                            _ => {}
                        }

                        if user_active
                            && matches!(idle_mgr.on_activity(Instant::now()), IdleTransition::WakeUp)
                        {
                            media_player = None;
                            if matches!(state.display_override, DisplayOverride::Screensaver(_)) {
                                state.display_override = DisplayOverride::None;
                            }
                            apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                            snapshot_dirty = true;
                        }

                        let actions = {
                            let (_, layer) = state.profile_mut_and_layer();
                            tracker.handle_hid_event(&ev, Instant::now(), |b: Button| {
                                layer
                                    .bindings
                                    .get(&b)
                                    .and_then(|bind| bind.long.as_ref())
                                    .is_some()
                            })
                        };
                        for act_ev in actions {
                            let bound = {
                                let (_, layer) = state.profile_mut_and_layer();
                                match act_ev {
                                    ButtonActionEvent::ShortPress(b) => {
                                        layer.bindings.get(&b).and_then(|bind| bind.short.clone())
                                    }
                                    ButtonActionEvent::LongPress(b) => {
                                        layer.bindings.get(&b).and_then(|bind| bind.long.clone())
                                    }
                                    _ => None,
                                }
                            };
                            if let Some(a) = bound {
                                if !state.is_gui_focused() {
                                    handle_action(&a, &mut state, &input, hid.as_ref(), &encoder, wave_phase);
                                    snapshot_dirty = true;
                                }
                            }
                        }
                    }
                    if let Some(e) = disconnect_err {
                        eprintln!("[HID] Disconnected ({e}).");
                        hid = None;
                        lcd = None;
                        state.short_mask = 0;
                        state.long_mask = 0;
                        state.pressed_mask = 0;
                        state.pressed_buttons.clear();
                        state.last_axes = [0.0; 6];
                        state.applied_hw_brightness = None;
                        state.applied_led_mask = None;
                        state.urgent_since = None;
                        state.hid_gap_avg_ms = 0.0;
                        state.hid_gap_max_ms = 0.0;
                        state.hid_burst_max = 0;
                        last_active_motion_rx = None;
                        axes_bus.publish([0.0; 6], 0);
                        encoder.clear_pending();
                        snapshot_dirty = true;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!("[HID] Disconnected ({e}).");
                    hid = None;
                    lcd = None;
                    state.short_mask = 0;
                    state.long_mask = 0;
                    state.pressed_mask = 0;
                    state.pressed_buttons.clear();
                    state.last_axes = [0.0; 6];
                    state.applied_hw_brightness = None;
                    state.applied_led_mask = None;
                    state.urgent_since = None;
                    state.hid_gap_avg_ms = 0.0;
                    state.hid_gap_max_ms = 0.0;
                    state.hid_burst_max = 0;
                    last_active_motion_rx = None;
                    axes_bus.publish([0.0; 6], 0);
                    encoder.clear_pending();
                    snapshot_dirty = true;
                }
            }
        } else {
            thread::sleep(Duration::from_millis(50));
        }

        // 5. Poll software Long Press timers & idle/screensaver/sleep transitions
        for act_ev in tracker.poll_timeouts(Instant::now()) {
            if let ButtonActionEvent::LongPress(b) = act_ev {
                let bound = {
                    let (_, layer) = state.profile_mut_and_layer();
                    layer.bindings.get(&b).and_then(|bind| bind.long.clone())
                };
                if let Some(a) = bound {
                    if !state.is_gui_focused() {
                        handle_action(&a, &mut state, &input, hid.as_ref(), &encoder, wave_phase);
                        snapshot_dirty = true;
                    }
                }
            }
        }

        match idle_mgr.tick(Instant::now(), &state.cfg.lcd, &state.cfg.screensaver) {
            IdleTransition::ShowScreensaver(path) => {
                media_player = None;
                state.display_override = DisplayOverride::Screensaver(path.clone());
                if matches!(media_kind(&path), Some(MediaKind::Gif | MediaKind::Video)) {
                    let want_b = state.hw_backlight_percent(false);
                    if let Some(ref h) = hid {
                        if state.applied_hw_brightness != Some(want_b)
                            && h.set_lcd_brightness(want_b).is_ok()
                        {
                            state.applied_hw_brightness = Some(want_b);
                        }
                    }
                    media_player = MediaPlayer::open(&path, state.cfg.screensaver.max_fps);
                    if media_player.is_none() {
                        eprintln!("[LCD] Failed to open animated screensaver: {}", path.display());
                    }
                } else {
                    apply_lcd_frame(&mut state, hid.as_ref(), &encoder, false, wave_phase);
                }
                snapshot_dirty = true;
            }
            IdleTransition::EnterSleep { .. } => {
                media_player = None;
                apply_lcd_frame(&mut state, hid.as_ref(), &encoder, true, wave_phase);
                snapshot_dirty = true;
            }
            IdleTransition::WakeUp | IdleTransition::None => {}
        }

        if matches!(idle_mgr.phase(), IdlePhase::Screensaver { .. }) {
            if let Some(ref mut player) = media_player {
                if let Some(bmp) = player.poll_frame(Instant::now(), state.soft_brightness) {
                    encoder.submit(LcdJob {
                        kind: LcdJobKind::SendBitmap(bmp),
                        urgent: false,
                    });
                }
            }
        } else if hid.is_some()
            && idle_mgr.phase() == IdlePhase::Active
            && matches!(state.display_override, DisplayOverride::None)
            && state.cfg.lcd.theme == LcdTheme::Admiralty
            && state.cfg.lcd.wave_fps > 0
            && last_input_activity.elapsed() >= Duration::from_millis(1500)
        {
            let fps = state.cfg.lcd.wave_fps.clamp(1, 12);
            let interval = Duration::from_millis(1000 / (fps as u64));
            if last_wave_tick.elapsed() >= interval {
                last_wave_tick = Instant::now();
                wave_phase = (wave_phase + 0.11 * (5.0 / (fps as f32))) % 628.3185;
                encoder.submit(state.build_lcd_job(wave_phase, false));
            }
        }

        // 6. Flush encoded LCD frame sequentially on this thread (serialized with MI_01 HID)
        if hid.is_some() {
            let allow_non_urgent = last_input_activity.elapsed() >= Duration::from_millis(1500);
            let allow_urgent = last_nonzero_motion.elapsed() >= Duration::from_millis(120)
                || state.urgent_since.is_some_and(|t| t.elapsed() >= Duration::from_millis(2500));
            if let Some(frame) = encoder.take_ready(allow_urgent, allow_non_urgent) {
                if frame.urgent {
                    state.urgent_since = None;
                }
                if lcd.is_none()
                    && last_lcd_err.is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                {
                    match LcdDevice::open(&SPACEMOUSE_ENTERPRISE) {
                        Ok(dev) => {
                            lcd = Some(dev);
                            last_lcd_err = None;
                            snapshot_dirty = true;
                        }
                        Err(_) => {
                            last_lcd_err = Some(Instant::now());
                        }
                    }
                }
                if let Some(ref dev) = lcd {
                    let t0 = Instant::now();
                    match dev.send_packets(&frame.packets) {
                        Ok(sizes) => {
                            state.lcd_send_ms = t0.elapsed().as_secs_f32() * 1000.0;
                            state.lcd_packet_bytes = sizes.iter().map(|&s| s as u32).sum();
                            snapshot_dirty = true;
                        }
                        Err(e) => {
                            eprintln!("[LCD] send_packets error: {e:#}");
                            lcd = None;
                            last_lcd_err = Some(Instant::now());
                            snapshot_dirty = true;
                        }
                    }
                }
            }
        }

        if snapshot_dirty
            || (motion_snapshot_pending && last_snapshot_sync.elapsed() >= Duration::from_millis(100))
        {
            sync_snapshot(
                &snapshot,
                &state,
                hid.is_some(),
                lcd.is_some(),
                idle_mgr.phase(),
            );
            snapshot_dirty = false;
            motion_snapshot_pending = false;
            last_snapshot_sync = Instant::now();
        }
    }

    encoder.shutdown();
    Ok(())
}

#[cfg(windows)]
struct TimerResolutionGuard;

#[cfg(windows)]
impl TimerResolutionGuard {
    fn acquire_1ms() -> Self {
        // SAFETY: paired with `timeEndPeriod(1)` in `Drop`.
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        Self
    }
}

#[cfg(windows)]
impl Drop for TimerResolutionGuard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
    }
}

#[cfg(not(windows))]
struct TimerResolutionGuard;

#[cfg(not(windows))]
impl TimerResolutionGuard {
    fn acquire_1ms() -> Self {
        Self
    }
}

#[cfg(windows)]
fn configure_realtime_process() {
    use std::mem::size_of;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
        HIGH_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    };

    unsafe {
        let proc_handle = GetCurrentProcess();
        let _ = SetPriorityClass(proc_handle, HIGH_PRIORITY_CLASS);
        // Opt out of Windows 11 EcoQoS and background timer coalescing.
        let throttling = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        let _ = SetProcessInformation(
            proc_handle,
            ProcessPowerThrottling,
            (&throttling as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

#[cfg(not(windows))]
fn configure_realtime_process() {}

#[cfg(windows)]
fn configure_realtime_worker_thread() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };

    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

#[cfg(not(windows))]
fn configure_realtime_worker_thread() {}

#[cfg(windows)]
struct SingleInstanceGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl SingleInstanceGuard {
    fn acquire(name: &str) -> Result<Option<Self>> {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        let err = unsafe { GetLastError() };
        if handle.is_null() {
            if err == ERROR_ACCESS_DENIED {
                return Ok(None);
            }
            return Err(anyhow::anyhow!("CreateMutexW failed with Win32 error {err}"));
        }
        if err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self(handle)))
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

// shortcut: non-Windows single-instance guard is a no-op, upgrade to flock on macOS Sequoia port
#[cfg(not(windows))]
struct SingleInstanceGuard;

#[cfg(not(windows))]
impl SingleInstanceGuard {
    fn acquire(_name: &str) -> Result<Option<Self>> {
        Ok(Some(Self))
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let Some(_instance_guard) = SingleInstanceGuard::acquire("Local\\WturValDaemonSingleInstance")?
    else {
        eprintln!("wturval-daemon is already running; exiting duplicate instance.");
        return Ok(());
    };
    configure_realtime_process();
    let _timer_guard = TimerResolutionGuard::acquire_1ms();
    let config_path = cli.config.unwrap_or_else(default_config_path);
    let cfg = AppConfig::load_or_create(&config_path)?;

    let snapshot = Arc::new(Mutex::new(DaemonStatusSnapshot::default()));
    let axes_bus = AxesBroadcaster::new();
    let shutdown = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<IpcCommand>();

    let _ipc = spawn_ipc_server(
        cli.ipc_port,
        Arc::clone(&snapshot),
        tx.clone(),
        axes_bus.clone(),
        Arc::clone(&shutdown),
    )?;
    println!("IPC & LCD Widget API listening on http://127.0.0.1:{}", cli.ipc_port);

    if cli.no_tray {
        run_daemon_loop(config_path, cfg, snapshot, axes_bus, rx, shutdown)?;
    } else {
        let cfg_path_worker = config_path.clone();
        let worker_shutdown = Arc::clone(&shutdown);
        let worker = thread::spawn(move || {
            if let Err(e) =
                run_daemon_loop(cfg_path_worker, cfg, snapshot, axes_bus, rx, worker_shutdown)
            {
                eprintln!("Daemon worker error: {e}");
            }
        });
        tray::run_tray_loop(&config_path, tx, shutdown)?;
        let _ = worker.join();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::drain_hid_burst;
    use wturval_core::hid::HidEvent;

    fn motion(tx: i16) -> HidEvent {
        HidEvent::Motion {
            tx,
            ty: 0,
            tz: 0,
            rx: 0,
            ry: 0,
            rz: 0,
        }
    }

    fn btn_short(codes: Vec<u8>) -> HidEvent {
        HidEvent::ButtonShort {
            codes,
            raw: Vec::new(),
        }
    }

    #[test]
    fn test_drain_hid_burst_coalesces_motion_and_preserves_buttons() {
        let mut queue = std::collections::VecDeque::from([
            btn_short(vec![0x0D]),
            motion(20),
            btn_short(vec![]),
            motion(0),
        ]);
        let (events, motion_count, err) =
            drain_hid_burst(motion(10), 128, || Ok(queue.pop_front()));
        assert!(err.is_none());
        assert_eq!(motion_count, 3);
        assert_eq!(
            events,
            vec![btn_short(vec![0x0D]), btn_short(vec![]), motion(0)]
        );
    }

    #[test]
    fn test_drain_hid_burst_caps_and_surfaces_disconnect() {
        let mut calls = 0usize;
        let (events, motion_count, err) = drain_hid_burst(motion(1), 2, || {
            calls += 1;
            Ok(Some(btn_short(vec![calls as u8])))
        });
        assert!(err.is_none());
        assert_eq!(calls, 2);
        assert_eq!(motion_count, 1);
        assert_eq!(
            events,
            vec![btn_short(vec![1]), btn_short(vec![2]), motion(1)]
        );

        let mut step = 0usize;
        let (events, motion_count, err) = drain_hid_burst(motion(5), 10, || {
            step += 1;
            match step {
                1 => Ok(Some(btn_short(vec![0x1B]))),
                2 => Err(anyhow::anyhow!("device unplugged")),
                _ => Ok(None),
            }
        });
        assert!(err.is_some());
        assert_eq!(motion_count, 1);
        assert_eq!(events, vec![btn_short(vec![0x1B]), motion(5)]);
    }

    #[test]
    fn test_is_gui_focused_detection() {
        let mut state = super::DaemonState::new(
            std::path::PathBuf::from("test.toml"),
            wturval_core::config::AppConfig::default_starter(),
        );
        assert!(!state.is_gui_focused());
        state.active_process = Some("wturval-gui.exe".to_string());
        assert!(state.is_gui_focused());
        state.active_process = Some("WturVal-GUI.EXE".to_string());
        assert!(state.is_gui_focused());
        state.active_process = Some("Plasticity.exe".to_string());
        assert!(!state.is_gui_focused());
    }

    #[cfg(windows)]
    #[test]
    fn test_single_instance_mutex_blocks_duplicate() {
        use super::SingleInstanceGuard;
        let name = format!("Local\\WturValTestMutex_{}", std::process::id());
        let guard1 = SingleInstanceGuard::acquire(&name)
            .expect("first acquire should not error")
            .expect("first acquire should succeed");
        let dup = SingleInstanceGuard::acquire(&name).expect("duplicate acquire should not error");
        assert!(dup.is_none(), "second acquire must return None while held");
        drop(guard1);
        let guard2 = SingleInstanceGuard::acquire(&name)
            .expect("re-acquire after drop should not error")
            .expect("re-acquire after drop should succeed");
        drop(guard2);
    }
}
