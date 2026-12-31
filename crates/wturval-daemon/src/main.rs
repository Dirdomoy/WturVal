mod idle;
mod input;
mod ipc;
mod media;
mod now_playing;
mod osd;
mod tray;
mod window;

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use wturval_core::buttons::{ButtonActionEvent, ButtonTracker};
use wturval_core::config::{Action, AppConfig, LcdConfig, LcdMode, LcdTheme, OutputMode};
use wturval_core::device::{Button, SPACEMOUSE_ENTERPRISE};
use wturval_core::hid::{HidController, HidEvent};
use wturval_core::lcd::{encode_frame_packets, image_to_bgr565_stretched, LcdDevice};
use wturval_core::lcd_render::{
    cells_from_slice, hud_status_from_profile, render_grid_with_cfg_at, render_now_playing,
    render_text_widget, CellView, HudStatus, MediaPlaybackState, NowPlayingView, WidgetLine,
};
use wturval_core::pipeline::{AxisPipeline, AxisValues};

use crate::idle::{media_kind, IdleManager, IdlePhase, IdleTransition, MediaKind};
use crate::input::InputEmulator;
use crate::ipc::{spawn_ipc_server, AxesBroadcaster, DaemonStatusSnapshot, IpcCommand};
use crate::media::MediaPlayer;
use crate::now_playing::NowPlayingMonitor;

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
    RenderNowPlaying {
        view: Box<NowPlayingView>,
        soft_brightness: f32,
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
    conn_gen: u64,
}

impl LcdJob {
    fn min_cooldown(&self) -> Duration {
        if self.urgent {
            MIN_URGENT_LCD_COOLDOWN
        } else if matches!(
            self.kind,
            LcdJobKind::RenderNowPlaying { .. } | LcdJobKind::SendBitmap(_)
        ) {
            MIN_MEDIA_LCD_COOLDOWN
        } else {
            MIN_WAVE_LCD_COOLDOWN
        }
    }

    fn into_packets(self) -> Option<Vec<Vec<u8>>> {
        let bmp = match self.kind {
            LcdJobKind::RenderGrid {
                status,
                cells,
                lcd_cfg,
                soft_brightness,
                wave_phase,
            } => render_grid_with_cfg_at(&status, &cells, &lcd_cfg, soft_brightness, wave_phase).ok(),
            LcdJobKind::RenderNowPlaying {
                view,
                soft_brightness,
            } => render_now_playing(&view, soft_brightness).ok(),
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
        encode_frame_packets(&bmp).ok()
    }
}

const MIN_URGENT_LCD_COOLDOWN: Duration = Duration::from_millis(130);
const MIN_WAVE_LCD_COOLDOWN: Duration = Duration::from_millis(185);
const MIN_MEDIA_LCD_COOLDOWN: Duration = Duration::from_millis(75);
const MAX_SAFE_WAVE_FPS: u8 = 5;
const MAX_SAFE_MEDIA_FPS: u8 = 12;
const USB_CTRL_GAP: Duration = Duration::from_millis(20);
const USB_PRE_BULK_SETTLE: Duration = Duration::from_millis(30);
const USB_SHUTDOWN_SETTLE: Duration = Duration::from_millis(50);

fn clamp_wave_fps(fps: u8) -> u8 {
    fps.min(MAX_SAFE_WAVE_FPS)
}

fn clamp_media_fps(fps: u8) -> u8 {
    fps.clamp(1, MAX_SAFE_MEDIA_FPS)
}

fn should_resume_media(puck_idle: Duration) -> bool {
    puck_idle >= Duration::from_secs(3)
}

/// Renders, raw-deflate encodes, and sends MI_00 LCD frames on a dedicated background thread
/// so HID 6DoF reads at 62.5 Hz never stall on USB Full-Speed bulk transfers.
/// Safety guards against LCD snow and MCU HID starvation: no ZLP packets, `usb_ctrl_lock`
/// serializes MI_00 bulk_out against rare MI_01 writes, and cooldown `while`-loops pace frames.
struct LcdWorker {
    in_slot: Arc<(Mutex<Option<LcdJob>>, Condvar)>,
    usb_ctrl_lock: Arc<Mutex<()>>,
    hid_ready: Arc<AtomicBool>,
    conn_gen: Arc<AtomicU64>,
    lcd_connected: Arc<AtomicBool>,
    non_urgent_gen: Arc<AtomicU64>,
    telemetry: Arc<Mutex<(f32, u32)>>,
    telemetry_gen: Arc<AtomicU64>,
    handle: Option<thread::JoinHandle<()>>,
}

impl LcdWorker {
    fn spawn(shutdown: Arc<AtomicBool>) -> Self {
        let in_slot: Arc<(Mutex<Option<LcdJob>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let usb_ctrl_lock = Arc::new(Mutex::new(()));
        let hid_ready = Arc::new(AtomicBool::new(false));
        let conn_gen = Arc::new(AtomicU64::new(0));
        let lcd_connected = Arc::new(AtomicBool::new(false));
        let non_urgent_gen = Arc::new(AtomicU64::new(0));
        let telemetry = Arc::new(Mutex::new((0.0f32, 0u32)));
        let telemetry_gen = Arc::new(AtomicU64::new(0));

        let in_bg = Arc::clone(&in_slot);
        let usb_bg = Arc::clone(&usb_ctrl_lock);
        let hid_bg = Arc::clone(&hid_ready);
        let conn_gen_bg = Arc::clone(&conn_gen);
        let lcd_conn_bg = Arc::clone(&lcd_connected);
        let non_urgent_bg = Arc::clone(&non_urgent_gen);
        let tel_bg = Arc::clone(&telemetry);
        let tel_gen_bg = Arc::clone(&telemetry_gen);

        let handle = thread::spawn(move || {
            let mut lcd: Option<LcdDevice> = None;
            let mut seen_conn_gen = 0u64;
            let mut pending_urgent: Option<Vec<Vec<u8>>> = None;
            let mut retry_count = 0u32;
            let mut next_open_at: Option<Instant> = None;
            let mut last_send_done: Option<Instant> = None;

            loop {
                let cur_gen = conn_gen_bg.load(Ordering::Acquire);
                if cur_gen != seen_conn_gen {
                    seen_conn_gen = cur_gen;
                    lcd = None;
                    pending_urgent = None;
                    retry_count = 0;
                    next_open_at = None;
                    lcd_conn_bg.store(false, Ordering::Relaxed);
                }

                let job = {
                    let (lock, cv) = &*in_bg;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };

                    if guard.is_none() {
                        if pending_urgent.is_some() && hid_bg.load(Ordering::Acquire) {
                            let wait = next_open_at
                                .map(|t| t.saturating_duration_since(Instant::now()))
                                .unwrap_or(Duration::ZERO)
                                .min(Duration::from_millis(100));
                            if !wait.is_zero() {
                                guard = match cv.wait_timeout(guard, wait) {
                                    Ok((g, _)) => g,
                                    Err(_) => return,
                                };
                            }
                            if shutdown.load(Ordering::Relaxed) {
                                break;
                            }
                            if conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen {
                                continue;
                            }
                            if guard.is_none()
                                && next_open_at.is_some_and(|t| Instant::now() < t)
                            {
                                continue;
                            }
                        } else {
                            while guard.is_none()
                                && !shutdown.load(Ordering::Relaxed)
                                && conn_gen_bg.load(Ordering::Acquire) == seen_conn_gen
                            {
                                guard = match cv.wait_timeout(guard, Duration::from_millis(100)) {
                                    Ok((g, _)) => g,
                                    Err(_) => return,
                                };
                            }
                            if shutdown.load(Ordering::Relaxed) {
                                break;
                            }
                            if conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen {
                                continue;
                            }
                        }
                    }

                    while let Some(done_at) = last_send_done {
                        if shutdown.load(Ordering::Relaxed)
                            || conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen
                        {
                            break;
                        }
                        if guard.is_none() && pending_urgent.is_none() {
                            break;
                        }
                        let cooldown = if pending_urgent.is_some() {
                            MIN_URGENT_LCD_COOLDOWN
                        } else if let Some(ref j) = *guard {
                            j.min_cooldown()
                        } else {
                            MIN_WAVE_LCD_COOLDOWN
                        };
                        let elapsed = done_at.elapsed();
                        if elapsed >= cooldown {
                            break;
                        }
                        let rem = cooldown - elapsed;
                        guard = match cv.wait_timeout(guard, rem) {
                            Ok((g, _)) => g,
                            Err(_) => return,
                        };
                    }
                    if shutdown.load(Ordering::Relaxed) {
                        break;
                    }
                    if conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen {
                        continue;
                    }

                    let now_gen = conn_gen_bg.load(Ordering::Acquire);
                    if !hid_bg.load(Ordering::Acquire) || now_gen != seen_conn_gen {
                        if !hid_bg.load(Ordering::Acquire)
                            || guard.as_ref().is_some_and(|j| j.conn_gen != now_gen)
                        {
                            *guard = None;
                        }
                        continue;
                    }

                    if lcd.is_none()
                        && pending_urgent.is_some()
                        && guard.as_ref().is_some_and(|j| !j.urgent)
                    {
                        *guard = None;
                    }

                    guard.take()
                };

                let (packets, pop_urgent, pop_gen) = if let Some(job) = job {
                    if job.conn_gen != seen_conn_gen {
                        continue;
                    }
                    let pop_urgent = job.urgent;
                    let pop_gen = non_urgent_bg.load(Ordering::Acquire);
                    let Some(packets) = job.into_packets() else {
                        continue;
                    };
                    if pop_urgent {
                        pending_urgent = None;
                    }
                    if shutdown.load(Ordering::Relaxed)
                        || conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen
                        || !hid_bg.load(Ordering::Acquire)
                        || (!pop_urgent && non_urgent_bg.load(Ordering::Acquire) != pop_gen)
                    {
                        continue;
                    }
                    (packets, pop_urgent, pop_gen)
                } else if let Some(pkts) = pending_urgent.take() {
                    if shutdown.load(Ordering::Relaxed)
                        || conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen
                        || !hid_bg.load(Ordering::Acquire)
                    {
                        continue;
                    }
                    (pkts, true, non_urgent_bg.load(Ordering::Acquire))
                } else {
                    continue;
                };

                if lcd.is_none() {
                    if next_open_at.is_some_and(|t| Instant::now() < t) {
                        if pop_urgent {
                            pending_urgent = Some(packets);
                        }
                        continue;
                    }
                    match LcdDevice::open(&SPACEMOUSE_ENTERPRISE) {
                        Ok(dev) => {
                            lcd = Some(dev);
                            retry_count = 0;
                            next_open_at = None;
                            lcd_conn_bg.store(true, Ordering::Relaxed);
                        }
                        Err(e) => {
                            retry_count = retry_count.saturating_add(1);
                            let backoff = if retry_count <= 8 {
                                Duration::from_millis(250)
                            } else {
                                Duration::from_secs(2)
                            };
                            next_open_at = Some(Instant::now() + backoff);
                            lcd_conn_bg.store(false, Ordering::Relaxed);
                            if retry_count == 1 || retry_count == 9 {
                                eprintln!("[LCD] open failed (attempt {retry_count}): {e:#}");
                            }
                            if pop_urgent {
                                pending_urgent = Some(packets);
                            }
                            continue;
                        }
                    }
                }

                if let Some(ref dev) = lcd {
                    let _ctrl_guard = match usb_bg.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    if shutdown.load(Ordering::Relaxed)
                        || conn_gen_bg.load(Ordering::Acquire) != seen_conn_gen
                        || !hid_bg.load(Ordering::Acquire)
                        || (!pop_urgent && non_urgent_bg.load(Ordering::Acquire) != pop_gen)
                    {
                        continue;
                    }
                    let t0 = Instant::now();
                    match dev.send_packets(&packets) {
                        Ok(sizes) => {
                            let ms = t0.elapsed().as_secs_f32() * 1000.0;
                            let bytes: u32 = sizes.iter().map(|&s| s as u32).sum();
                            last_send_done = Some(Instant::now());
                            if let Ok(mut t) = tel_bg.lock() {
                                *t = (ms, bytes);
                            }
                            tel_gen_bg.fetch_add(1, Ordering::Release);
                        }
                        Err(e) => {
                            eprintln!("[LCD] send_packets error: {e:#}");
                            lcd = None;
                            lcd_conn_bg.store(false, Ordering::Relaxed);
                            retry_count = retry_count.saturating_add(1);
                            next_open_at = Some(Instant::now() + Duration::from_millis(300));
                            if pop_urgent {
                                pending_urgent = Some(packets);
                            }
                        }
                    }
                }
            }
        });

        Self {
            in_slot,
            usb_ctrl_lock,
            hid_ready,
            conn_gen,
            lcd_connected,
            non_urgent_gen,
            telemetry,
            telemetry_gen,
            handle: Some(handle),
        }
    }

    fn cancel_non_urgent(&self) {
        self.non_urgent_gen.fetch_add(1, Ordering::Release);
        if let Ok(mut guard) = self.in_slot.0.lock() {
            if guard.as_ref().is_some_and(|j| !j.urgent) {
                *guard = None;
            }
        }
    }

    fn submit(&self, mut job: LcdJob) {
        job.conn_gen = self.conn_gen.load(Ordering::Acquire);
        let (lock, cv) = &*self.in_slot;
        if let Ok(mut guard) = lock.lock() {
            let keep_existing_urgent =
                guard.as_ref().is_some_and(|j| j.urgent && j.conn_gen == job.conn_gen) && !job.urgent;
            if !keep_existing_urgent {
                *guard = Some(job);
                cv.notify_one();
            }
        }
    }

    fn with_usb_ctrl_lock<F, R>(&self, f: F) -> R
    where
        F: FnOnce() -> R,
    {
        let _guard = self.usb_ctrl_lock.lock().unwrap_or_else(|e| e.into_inner());
        f()
    }

    fn set_hid_connected(&self, connected: bool) {
        let new_gen = self.conn_gen.fetch_add(1, Ordering::AcqRel) + 1;
        self.hid_ready.store(connected, Ordering::Release);
        if let Ok(mut g) = self.in_slot.0.lock() {
            if !connected || g.as_ref().is_some_and(|j| j.conn_gen != new_gen) {
                *g = None;
            }
        }
        self.in_slot.1.notify_all();
    }

    fn is_lcd_connected(&self) -> bool {
        self.lcd_connected.load(Ordering::Relaxed)
    }

    fn telemetry(&self) -> (u64, f32, u32) {
        let gen = self.telemetry_gen.load(Ordering::Acquire);
        let (ms, bytes) = self.telemetry.lock().map(|t| *t).unwrap_or((0.0, 0));
        (gen, ms, bytes)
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
    global_overlay_layer: Option<usize>,
    lcd_mode: LcdMode,
    lock_rotation: bool,
    lock_translation: bool,
    dominant_axis: bool,
    speed_step: usize,
    led_on: bool,
    soft_brightness: f32,
    display_override: DisplayOverride,
    last_axes: [f32; 6],
    mask03: u32,
    short_mask: u32,
    long_mask: u32,
    pressed_mask: u32,
    pressed_buttons: Vec<String>,
    applied_hw_brightness: Option<u8>,
    applied_led_mask: Option<u8>,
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
            global_overlay_layer: None,
            lcd_mode: LcdMode::Keys,
            lock_rotation: false,
            lock_translation: false,
            dominant_axis: false,
            speed_step: 1, // [0.5, 1.0, 1.5, 2.0]
            led_on: true,
            soft_brightness: soft,
            display_override: DisplayOverride::None,
            last_axes: [0.0; 6],
            mask03: 0,
            short_mask: 0,
            long_mask: 0,
            pressed_mask: 0,
            pressed_buttons: Vec::new(),
            applied_hw_brightness: None,
            applied_led_mask: None,
            hid_gap_avg_ms: 0.0,
            hid_gap_max_ms: 0.0,
            hid_burst_max: 0,
            lcd_send_ms: 0.0,
            lcd_packet_bytes: 0,
        }
    }

    fn is_gui_process_name(name: &str) -> bool {
        name.eq_ignore_ascii_case("wturval-gui.exe") || name.eq_ignore_ascii_case("WturVal.exe")
    }

    fn is_gui_focused(&self) -> bool {
        self.active_process
            .as_deref()
            .is_some_and(Self::is_gui_process_name)
    }

    fn should_pause_waves_on_os_input(&self) -> bool {
        !self.is_gui_focused()
            && self.profile_mut_and_layer().0.output_mode == OutputMode::Native3d
    }

    fn on_foreground_process(&mut self, proc_name: &str) -> bool {
        self.active_process = Some(proc_name.to_string());
        if self.is_gui_focused() {
            return false;
        }
        self.switch_profile_for_process(Some(proc_name))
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
        let mut axis = self.cfg.resolve_axis_config(self.profile_idx);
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
            if self.cfg.is_global_profile(new_idx) {
                if let Some(ov) = self.global_overlay_layer.take() {
                    let len = self.cfg.profiles[new_idx].layers.len().max(1);
                    self.layer_idx = ov.min(len - 1);
                } else {
                    self.layer_idx = 0;
                }
            } else {
                self.layer_idx = 0;
            }
            return true;
        }
        false
    }

    fn apply_gui_context(&mut self, profile_idx: usize, layer_idx: usize) -> bool {
        if !self.is_gui_focused() || self.cfg.profiles.is_empty() {
            return false;
        }
        let p_idx = profile_idx.min(self.cfg.profiles.len() - 1);
        let l_idx = layer_idx.min(self.cfg.profiles[p_idx].layers.len().saturating_sub(1));
        let changed = self.profile_idx != p_idx
            || self.layer_idx != l_idx
            || self.global_overlay_layer.is_some();
        self.profile_idx = p_idx;
        self.layer_idx = l_idx;
        self.global_overlay_layer = None;
        changed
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

    fn build_lcd_job(
        &self,
        wave_phase: f32,
        now_playing: Option<&NowPlayingView>,
        urgent: bool,
    ) -> LcdJob {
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
            DisplayOverride::None if self.lcd_mode == LcdMode::Media => LcdJobKind::RenderNowPlaying {
                view: Box::new(now_playing.cloned().unwrap_or_default()),
                soft_brightness: self.soft_brightness,
            },
            DisplayOverride::None => {
                let (profile, _) = self.profile_mut_and_layer();
                let mut status = if let Some(g_l) = self.global_overlay_layer {
                    let g_prof = self.cfg.global_profile();
                    let g_count = g_prof.layers.len().max(1);
                    let g_idx = g_l.min(g_count - 1);
                    let g_name = g_prof
                        .layers
                        .get(g_idx)
                        .map(|l| l.name.as_str())
                        .unwrap_or("Layer");
                    HudStatus {
                        profile_name: profile.name.clone(),
                        layer_name: format!("Global: {g_name}"),
                        layer_index: g_idx,
                        layer_count: g_count,
                        lock_rotation: false,
                        lock_translation: false,
                        dominant_axis: false,
                        speed_label: String::new(),
                        led_on: self.led_on,
                    }
                } else {
                    hud_status_from_profile(profile, self.layer_idx, self.led_on)
                };
                let eff = self.effective_axis_cfg();
                status.lock_rotation = eff.lock_rotation;
                status.lock_translation = eff.lock_translation;
                status.dominant_axis = eff.dominant_axis;
                status.speed_label = format!("{:.1}x", eff.global_speed);
                let resolved = self.cfg.resolve_lcd_cells(
                    self.profile_idx,
                    self.layer_idx,
                    self.global_overlay_layer,
                );
                let cells = Box::new(cells_from_slice(&resolved));
                LcdJobKind::RenderGrid {
                    status,
                    cells,
                    lcd_cfg: self.cfg.lcd.clone(),
                    soft_brightness: self.soft_brightness,
                    wave_phase,
                }
            }
        };
        LcdJob {
            kind,
            urgent,
            conn_gen: 0,
        }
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
        if let Some(g_l) = state.global_overlay_layer {
            let g_prof = state.cfg.global_profile();
            let g_idx = g_l.min(g_prof.layers.len().saturating_sub(1));
            let g_name = g_prof
                .layers
                .get(g_idx)
                .map(|l| l.name.as_str())
                .unwrap_or("Layer");
            g.layer_name = format!("Global: {g_name}");
            g.layer_index = g_idx;
        } else {
            g.layer_name = layer.name.clone();
            g.layer_index = state.layer_idx;
        }
        g.global_overlay_layer = state.global_overlay_layer;
        g.lcd_mode = state.lcd_mode;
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

fn turn_off_device_display(hid: Option<&HidController>) {
    if let Some(h) = hid {
        // Give MCU time to finish any final MI_00 LCD frame before sending MI_01 power-off writes.
        thread::sleep(USB_SHUTDOWN_SETTLE);
        if let Err(e) = h.set_lcd_brightness(0) {
            eprintln!("[HID] shutdown set_lcd_brightness(0) error: {e:#}");
        }
        thread::sleep(USB_CTRL_GAP);
        if let Err(e) = h.set_led(0x00) {
            eprintln!("[HID] shutdown set_led(0) error: {e:#}");
        }
        thread::sleep(USB_CTRL_GAP);
    }
}

fn apply_lcd_frame(
    state: &mut DaemonState,
    hid: Option<&HidController>,
    lcd_worker: &LcdWorker,
    sleeping: bool,
    wave_phase: f32,
    now_playing: &NowPlayingMonitor,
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
        let need_b = state.applied_hw_brightness != Some(want_b);
        let need_led = state.applied_led_mask != Some(want_led);
        if need_b || need_led {
            lcd_worker.with_usb_ctrl_lock(|| {
                if need_b {
                    match h.set_lcd_brightness(want_b) {
                        Ok(()) => state.applied_hw_brightness = Some(want_b),
                        Err(e) => eprintln!("[HID] set_lcd_brightness({want_b}) error: {e:#}"),
                    }
                    if need_led {
                        thread::sleep(USB_CTRL_GAP);
                    }
                }
                if need_led {
                    match h.set_led(want_led) {
                        Ok(()) => state.applied_led_mask = Some(want_led),
                        Err(e) => eprintln!("[HID] set_led(0x{want_led:02X}) error: {e:#}"),
                    }
                }
                if !sleeping {
                    thread::sleep(USB_PRE_BULK_SETTLE);
                }
            });
        }
    }
    if sleeping {
        return;
    }
    let np_view = (state.lcd_mode == LcdMode::Media).then(|| now_playing.snapshot());
    lcd_worker.submit(state.build_lcd_job(wave_phase, np_view.as_ref(), true));
}

fn action_allowed_while_gui_focused(action: &Action) -> bool {
    matches!(
        action,
        Action::ToggleLockRotation
            | Action::ToggleLockTranslation
            | Action::ToggleDominantAxis
            | Action::ToggleLed
            | Action::CycleSpeed
            | Action::NextLayer
            | Action::SwitchLayer { .. }
            | Action::ToggleGlobalLayer { .. }
            | Action::ToggleLcdMode { .. }
            | Action::CycleLcdMode
    )
}

fn layer_osd_request(state: &DaemonState) -> osd::OsdRequest {
    let profile = state.profile_mut_and_layer().0;
    if let Some(g_l) = state.global_overlay_layer {
        let g_prof = state.cfg.global_profile();
        let g_count = g_prof.layers.len().max(1);
        let g_idx = g_l.min(g_count - 1);
        let g_name = g_prof
            .layers
            .get(g_idx)
            .map(|l| l.name.as_str())
            .unwrap_or("Layer");
        osd::OsdRequest {
            profile: profile.name.clone(),
            layer: format!("Global: {g_name}"),
            badge: "GLOBAL".to_string(),
            is_global_overlay: true,
        }
    } else {
        let count = profile.layers.len().max(1);
        let idx = state.layer_idx.min(count - 1);
        let layer_name = profile
            .layers
            .get(idx)
            .map(|l| l.name.as_str())
            .unwrap_or("Layer");
        osd::OsdRequest {
            profile: profile.name.clone(),
            layer: layer_name.to_string(),
            badge: format!("{}/{}", idx + 1, count),
            is_global_overlay: false,
        }
    }
}

fn wake_idle_for_ipc(
    idle_mgr: &mut IdleManager,
    state: &mut DaemonState,
    media_player: &mut Option<MediaPlayer>,
    now_playing: &NowPlayingMonitor,
    now: Instant,
) {
    if matches!(idle_mgr.on_activity(now), IdleTransition::WakeUp) {
        *media_player = None;
        if matches!(state.display_override, DisplayOverride::Screensaver(_)) {
            state.display_override = DisplayOverride::None;
        }
        now_playing.set_active(state.lcd_mode == LcdMode::Media);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_action(
    action: &Action,
    state: &mut DaemonState,
    input: &InputEmulator,
    hid: Option<&HidController>,
    lcd_worker: &LcdWorker,
    wave_phase: f32,
    now_playing: &NowPlayingMonitor,
    osd: &osd::OsdNotifier,
) {
    match action {
        Action::None => {}
        Action::NextLayer => {
            if state.global_overlay_layer.take().is_none() {
                let len = state.profile_mut_and_layer().0.layers.len().max(1);
                state.layer_idx = (state.layer_idx + 1) % len;
            }
            state.lcd_mode = LcdMode::Keys;
            now_playing.set_active(false);
            state.display_override = DisplayOverride::None;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
            osd.show(layer_osd_request(state));
        }
        Action::SwitchLayer { index } => {
            state.global_overlay_layer = None;
            let len = state.profile_mut_and_layer().0.layers.len().max(1);
            state.layer_idx = (*index).min(len - 1);
            state.lcd_mode = LcdMode::Keys;
            now_playing.set_active(false);
            state.display_override = DisplayOverride::None;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
            osd.show(layer_osd_request(state));
        }
        Action::ToggleGlobalLayer { index } => {
            let g_len = state.cfg.global_profile().layers.len().max(1);
            let target = (*index).min(g_len - 1);
            if state.cfg.is_global_profile(state.profile_idx) {
                state.global_overlay_layer = None;
                state.layer_idx = if state.layer_idx == target { 0 } else { target };
            } else {
                state.global_overlay_layer = if state.global_overlay_layer == Some(target) {
                    None
                } else {
                    Some(target)
                };
            }
            state.lcd_mode = LcdMode::Keys;
            now_playing.set_active(false);
            state.display_override = DisplayOverride::None;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
            osd.show(layer_osd_request(state));
        }
        Action::ToggleLcdMode { mode } => {
            state.lcd_mode = if state.lcd_mode == *mode {
                LcdMode::Keys
            } else {
                *mode
            };
            state.display_override = DisplayOverride::None;
            now_playing.set_active(state.lcd_mode == LcdMode::Media);
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::CycleLcdMode => {
            state.lcd_mode = match state.lcd_mode {
                LcdMode::Keys => LcdMode::Media,
                LcdMode::Media => LcdMode::Keys,
            };
            state.display_override = DisplayOverride::None;
            now_playing.set_active(state.lcd_mode == LcdMode::Media);
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::ToggleLockRotation => {
            state.lock_rotation = !state.lock_rotation;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::ToggleLockTranslation => {
            state.lock_translation = !state.lock_translation;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::ToggleDominantAxis => {
            state.dominant_axis = !state.dominant_axis;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::ToggleLed => {
            state.led_on = !state.led_on;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
        }
        Action::CycleSpeed => {
            state.speed_step = (state.speed_step + 1) % 4;
            apply_lcd_frame(state, hid, lcd_worker, false, wave_phase, now_playing);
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

#[derive(PartialEq, Eq)]
struct MediaFrameSig {
    title: String,
    artist: String,
    status: MediaPlaybackState,
    pos_sec: u64,
    dur_sec: u64,
    bars_q: [u8; 24],
    has_audio: bool,
    has_cover: bool,
}

impl MediaFrameSig {
    fn from_view(v: &NowPlayingView) -> Self {
        let mut bars_q = [0u8; 24];
        for (i, &b) in v.bars.iter().enumerate() {
            bars_q[i] = (b.clamp(0.0, 1.0) * 8.0).round() as u8;
        }
        Self {
            title: v.title.clone(),
            artist: v.artist.clone(),
            status: v.status,
            pos_sec: v.position_ms / 1000,
            dur_sec: v.duration_ms / 1000,
            bars_q,
            has_audio: v.has_audio_signal,
            has_cover: v.cover_rgba.is_some(),
        }
    }
}

fn run_daemon_loop(
    config_path: PathBuf,
    cfg: AppConfig,
    snapshot: Arc<Mutex<DaemonStatusSnapshot>>,
    axes_bus: AxesBroadcaster,
    rx: Receiver<IpcCommand>,
    now_playing: NowPlayingMonitor,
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
    let lcd_worker = LcdWorker::spawn(Arc::clone(&shutdown));
    let osd = osd::OsdNotifier::spawn(Arc::clone(&shutdown));
    let mut last_lcd_tel_gen = 0u64;
    let mut last_lcd_connected = false;
    let mut last_reconnect = Instant::now() - Duration::from_secs(5);
    let mut last_wall_clock = std::time::SystemTime::now();
    let mut last_window_poll = Instant::now() - Duration::from_secs(1);
    let mut last_motion_step = Instant::now();
    let mut last_input_activity = Instant::now();
    let mut last_puck_activity = Instant::now() - Duration::from_secs(3);
    let mut last_os_input_tick = window::last_system_input_tick();
    let mut last_active_motion_rx: Option<Instant> = None;
    let mut hid_gap_max_at = Instant::now();
    let mut hid_burst_max_at = Instant::now();
    let mut last_snapshot_sync = Instant::now() - Duration::from_secs(1);
    let mut snapshot_dirty = true;
    let mut motion_snapshot_pending = false;
    let mut wave_phase = 0.0f32;
    let mut last_wave_tick = Instant::now();
    let mut last_media_tick = Instant::now();
    let mut last_media_sig: Option<MediaFrameSig> = None;
    let mut media_player: Option<MediaPlayer> = None;

    println!(
        "wturval-daemon started (config: {})",
        state.config_path.display()
    );

    while !shutdown.load(Ordering::Relaxed) {
        let now = Instant::now();
        let wall_now = std::time::SystemTime::now();
        if let Ok(elapsed) = wall_now.duration_since(last_wall_clock) {
            if elapsed >= Duration::from_secs(12) {
                eprintln!(
                    "[PWR] System resume detected (wall jump {}s); refreshing USB/HID handles.",
                    elapsed.as_secs()
                );
                if hid.is_some() {
                    hid = None;
                    state.applied_hw_brightness = None;
                    state.applied_led_mask = None;
                    last_media_sig = None;
                    lcd_worker.set_hid_connected(false);
                    last_reconnect = now - Duration::from_secs(5);
                    snapshot_dirty = true;
                }
            }
        }
        last_wall_clock = wall_now;

        // 1. Connect / reconnect USB HID & notify LCD worker
        if hid.is_none() && last_reconnect.elapsed() >= Duration::from_secs(1) {
            last_reconnect = now;
            if let Ok(h) = HidController::open(&SPACEMOUSE_ENTERPRISE) {
                println!("[HID] Connected.");
                state.applied_hw_brightness = None;
                state.applied_led_mask = None;
                lcd_worker.set_hid_connected(true);
                apply_lcd_frame(&mut state, Some(&h), &lcd_worker, false, wave_phase, &now_playing);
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
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    snapshot_dirty = true;
                }
                IpcCommand::ClearWidget => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    media_player = None;
                    state.display_override = DisplayOverride::None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    snapshot_dirty = true;
                }
                IpcCommand::ReloadConfig => {
                    if let Ok(new_cfg) = AppConfig::load_or_create(&state.config_path) {
                        wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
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
                        if state.is_gui_focused() {
                            state.profile_idx = state
                                .profile_idx
                                .min(state.cfg.profiles.len().saturating_sub(1));
                            let layer_count = state.profile_mut_and_layer().0.layers.len();
                            state.layer_idx = state.layer_idx.min(layer_count.saturating_sub(1));
                        } else {
                            let proc_copy = state.active_process.clone();
                            state.switch_profile_for_process(proc_copy.as_deref());
                        }
                        if let Some(g_l) = state.global_overlay_layer {
                            if g_l >= state.cfg.global_profile().layers.len() {
                                state.global_overlay_layer = None;
                            }
                        }
                        if media_player.is_none() {
                            apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                        }
                        snapshot_dirty = true;
                    }
                }
                IpcCommand::ToggleLed => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    state.led_on = !state.led_on;
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    snapshot_dirty = true;
                }
                IpcCommand::NextLayer => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    media_player = None;
                    if state.global_overlay_layer.take().is_none() {
                        let len = state.profile_mut_and_layer().0.layers.len().max(1);
                        state.layer_idx = (state.layer_idx + 1) % len;
                    }
                    state.lcd_mode = LcdMode::Keys;
                    now_playing.set_active(false);
                    state.display_override = DisplayOverride::None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    osd.show(layer_osd_request(&state));
                    snapshot_dirty = true;
                }
                IpcCommand::SetLcdMode(mode) => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    media_player = None;
                    state.lcd_mode = mode;
                    state.display_override = DisplayOverride::None;
                    now_playing.set_active(state.lcd_mode == LcdMode::Media);
                    last_media_sig = None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    snapshot_dirty = true;
                }
                IpcCommand::CycleLcdMode => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    media_player = None;
                    state.lcd_mode = match state.lcd_mode {
                        LcdMode::Keys => LcdMode::Media,
                        LcdMode::Media => LcdMode::Keys,
                    };
                    state.display_override = DisplayOverride::None;
                    now_playing.set_active(state.lcd_mode == LcdMode::Media);
                    last_media_sig = None;
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    snapshot_dirty = true;
                }
                IpcCommand::SetSoftBrightness(val) => {
                    wake_idle_for_ipc(&mut idle_mgr, &mut state, &mut media_player, &now_playing, now);
                    state.soft_brightness = val.clamp(0.05, 1.0);
                    if media_player.is_none() {
                        last_media_sig = None;
                        apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                    }
                    snapshot_dirty = true;
                }
                IpcCommand::SetGuiContext {
                    profile_idx,
                    layer_idx,
                } => {
                    if !state.is_gui_focused() {
                        if let Some(proc_name) = window::active_process_name() {
                            if DaemonState::is_gui_process_name(&proc_name) {
                                state.active_process = Some(proc_name);
                            }
                        }
                    }
                    if state.apply_gui_context(profile_idx, layer_idx) {
                        wake_idle_for_ipc(
                            &mut idle_mgr,
                            &mut state,
                            &mut media_player,
                            &now_playing,
                            now,
                        );
                        apply_lcd_frame(
                            &mut state,
                            hid.as_ref(),
                            &lcd_worker,
                            false,
                            wave_phase,
                            &now_playing,
                        );
                        snapshot_dirty = true;
                    }
                }
                IpcCommand::Shutdown => {
                    media_player = None;
                    shutdown.store(true, Ordering::Relaxed);
                }
            }
        }

        // 3. Poll foreground window & OS input activity every 30ms; update foreground process first
        // so switching to GUI/Desktop clears 3D OS-input pause before checking GetLastInputInfo.
        if last_window_poll.elapsed() >= Duration::from_millis(30) {
            last_window_poll = now;
            if let Some(proc_name) = window::active_process_name() {
                if state.active_process.as_deref() != Some(proc_name.as_str()) {
                    let switched = state.on_foreground_process(&proc_name);
                    snapshot_dirty = true;
                    if switched {
                        input.reset_scroll();
                        if matches!(state.display_override, DisplayOverride::None)
                            && idle_mgr.phase() == IdlePhase::Active
                        {
                            apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                        }
                    }
                }
            }
            if let Some(tick) = window::last_system_input_tick() {
                if last_os_input_tick != Some(tick) {
                    last_os_input_tick = Some(tick);
                    if state.lcd_mode == LcdMode::Keys && state.should_pause_waves_on_os_input() {
                        last_input_activity = now;
                        lcd_worker.cancel_non_urgent();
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
                                    last_input_activity = t;
                                    last_puck_activity = t;
                                    last_media_sig = None;
                                    lcd_worker.cancel_non_urgent();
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
                            HidEvent::ButtonsMask { mask, .. } => {
                                state.mask03 = Button::mask_from_hid03(*mask);
                                state.pressed_mask =
                                    state.mask03 | state.short_mask | state.long_mask;
                                axes_bus.publish(state.last_axes, state.pressed_mask);
                                state.pressed_buttons = pressed_buttons_from_mask(state.pressed_mask);
                                snapshot_dirty = true;
                                if *mask != 0 {
                                    let t = Instant::now();
                                    last_input_activity = t;
                                    last_puck_activity = t;
                                    last_media_sig = None;
                                    lcd_worker.cancel_non_urgent();
                                    user_active = true;
                                }
                            }
                            HidEvent::ButtonShort { codes, .. } => {
                                state.short_mask = Button::mask_from_codes(codes);
                                state.pressed_mask =
                                    state.mask03 | state.short_mask | state.long_mask;
                                axes_bus.publish(state.last_axes, state.pressed_mask);
                                state.pressed_buttons = pressed_buttons_from_mask(state.pressed_mask);
                                let t = Instant::now();
                                last_input_activity = t;
                                last_puck_activity = t;
                                last_media_sig = None;
                                lcd_worker.cancel_non_urgent();
                                snapshot_dirty = true;
                                user_active = true;
                            }
                            HidEvent::ButtonLong { codes, .. } => {
                                state.long_mask = Button::mask_from_codes(codes);
                                state.pressed_mask =
                                    state.mask03 | state.short_mask | state.long_mask;
                                axes_bus.publish(state.last_axes, state.pressed_mask);
                                state.pressed_buttons = pressed_buttons_from_mask(state.pressed_mask);
                                let t = Instant::now();
                                last_input_activity = t;
                                last_puck_activity = t;
                                last_media_sig = None;
                                lcd_worker.cancel_non_urgent();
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
                            now_playing.set_active(state.lcd_mode == LcdMode::Media);
                            last_media_sig = None;
                            apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                            snapshot_dirty = true;
                        }

                        let actions = tracker.handle_hid_event(&ev, Instant::now(), |b: Button| {
                            state
                                .cfg
                                .resolve_binding(
                                    state.profile_idx,
                                    state.layer_idx,
                                    state.global_overlay_layer,
                                    b,
                                )
                                .and_then(|bind| bind.long)
                                .is_some_and(|a| a.is_active())
                        });
                        for act_ev in actions {
                            let bound = match act_ev {
                                ButtonActionEvent::ShortPress(b) => state
                                    .cfg
                                    .resolve_binding(
                                        state.profile_idx,
                                        state.layer_idx,
                                        state.global_overlay_layer,
                                        b,
                                    )
                                    .and_then(|bind| bind.short),
                                ButtonActionEvent::LongPress(b) => state
                                    .cfg
                                    .resolve_binding(
                                        state.profile_idx,
                                        state.layer_idx,
                                        state.global_overlay_layer,
                                        b,
                                    )
                                    .and_then(|bind| bind.long),
                                _ => None,
                            };
                            if let Some(a) = bound.filter(|a| a.is_active()) {
                                if !state.is_gui_focused() || action_allowed_while_gui_focused(&a) {
                                    handle_action(
                                        &a,
                                        &mut state,
                                        &input,
                                        hid.as_ref(),
                                        &lcd_worker,
                                        wave_phase,
                                        &now_playing,
                                        &osd,
                                    );
                                    snapshot_dirty = true;
                                }
                            }
                        }
                    }
                    if let Some(e) = disconnect_err {
                        eprintln!("[HID] Disconnected ({e}).");
                        hid = None;
                        state.mask03 = 0;
                        state.short_mask = 0;
                        state.long_mask = 0;
                        state.pressed_mask = 0;
                        state.pressed_buttons.clear();
                        state.last_axes = [0.0; 6];
                        state.applied_hw_brightness = None;
                        state.applied_led_mask = None;
                        state.hid_gap_avg_ms = 0.0;
                        state.hid_gap_max_ms = 0.0;
                        state.hid_burst_max = 0;
                        last_active_motion_rx = None;
                        axes_bus.publish([0.0; 6], 0);
                        lcd_worker.set_hid_connected(false);
                        snapshot_dirty = true;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!("[HID] Disconnected ({e}).");
                    hid = None;
                    state.mask03 = 0;
                    state.short_mask = 0;
                    state.long_mask = 0;
                    state.pressed_mask = 0;
                    state.pressed_buttons.clear();
                    state.last_axes = [0.0; 6];
                    state.applied_hw_brightness = None;
                    state.applied_led_mask = None;
                    state.hid_gap_avg_ms = 0.0;
                    state.hid_gap_max_ms = 0.0;
                    state.hid_burst_max = 0;
                    last_active_motion_rx = None;
                    axes_bus.publish([0.0; 6], 0);
                    lcd_worker.set_hid_connected(false);
                    snapshot_dirty = true;
                }
            }
        } else {
            thread::sleep(Duration::from_millis(50));
        }

        // 5. Poll software Long Press timers & idle/screensaver/sleep transitions
        for act_ev in tracker.poll_timeouts(Instant::now()) {
            if let ButtonActionEvent::LongPress(b) = act_ev {
                let bound = state
                    .cfg
                    .resolve_binding(
                        state.profile_idx,
                        state.layer_idx,
                        state.global_overlay_layer,
                        b,
                    )
                    .and_then(|bind| bind.long);
                if let Some(a) = bound.filter(|a| a.is_active()) {
                    if !state.is_gui_focused() || action_allowed_while_gui_focused(&a) {
                        handle_action(
                            &a,
                            &mut state,
                            &input,
                            hid.as_ref(),
                            &lcd_worker,
                            wave_phase,
                            &now_playing,
                            &osd,
                        );
                        snapshot_dirty = true;
                    }
                }
            }
        }

        match idle_mgr.tick(Instant::now(), &state.cfg.lcd, &state.cfg.screensaver) {
            IdleTransition::ShowScreensaver(path) => {
                media_player = None;
                now_playing.set_active(false);
                state.display_override = DisplayOverride::Screensaver(path.clone());
                if matches!(media_kind(&path), Some(MediaKind::Gif | MediaKind::Video)) {
                    let want_b = state.hw_backlight_percent(false);
                    if let Some(ref h) = hid {
                        if state.applied_hw_brightness != Some(want_b) {
                            lcd_worker.with_usb_ctrl_lock(|| {
                                if h.set_lcd_brightness(want_b).is_ok() {
                                    state.applied_hw_brightness = Some(want_b);
                                }
                            });
                        }
                    }
                    media_player = MediaPlayer::open(&path, state.cfg.screensaver.max_fps);
                    if media_player.is_none() {
                        eprintln!("[LCD] Failed to open animated screensaver: {}", path.display());
                    }
                } else {
                    apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, false, wave_phase, &now_playing);
                }
                snapshot_dirty = true;
            }
            IdleTransition::EnterSleep { .. } => {
                media_player = None;
                now_playing.set_active(false);
                apply_lcd_frame(&mut state, hid.as_ref(), &lcd_worker, true, wave_phase, &now_playing);
                snapshot_dirty = true;
            }
            IdleTransition::WakeUp | IdleTransition::None => {}
        }

        if matches!(idle_mgr.phase(), IdlePhase::Screensaver { .. }) {
            if let Some(ref mut player) = media_player {
                if let Some(bmp) = player.poll_frame(Instant::now(), state.soft_brightness) {
                    lcd_worker.submit(LcdJob {
                        kind: LcdJobKind::SendBitmap(bmp),
                        urgent: false,
                        conn_gen: 0,
                    });
                }
            }
        } else if hid.is_some()
            && idle_mgr.phase() == IdlePhase::Active
            && matches!(state.display_override, DisplayOverride::None)
        {
            if state.lcd_mode == LcdMode::Media {
                // Zero-jitter 6DoF priority: pause while SpaceMouse puck/buttons are active,
                // and resume 3s after releasing the puck (independent of regular OS mouse/keyboard).
                if should_resume_media(last_puck_activity.elapsed()) {
                    let fps = clamp_media_fps(state.cfg.lcd.media_fps);
                    let interval = Duration::from_millis(1000 / (fps as u64));
                    if last_media_tick.elapsed() >= interval {
                        last_media_tick = Instant::now();
                        let view = now_playing.snapshot();
                        let sig = MediaFrameSig::from_view(&view);
                        if last_media_sig.as_ref() != Some(&sig) {
                            last_media_sig = Some(sig);
                            lcd_worker.submit(state.build_lcd_job(wave_phase, Some(&view), false));
                        }
                    }
                }
            } else if state.cfg.lcd.theme == LcdTheme::Admiralty
                && state.cfg.lcd.wave_fps > 0
                && last_input_activity.elapsed() >= Duration::from_secs(3)
            {
                if let Some(tick) = window::last_system_input_tick() {
                    if last_os_input_tick != Some(tick) {
                        last_os_input_tick = Some(tick);
                        if state.should_pause_waves_on_os_input() {
                            last_input_activity = Instant::now();
                            lcd_worker.cancel_non_urgent();
                        }
                    }
                }
                if last_input_activity.elapsed() >= Duration::from_secs(3) {
                    let fps = clamp_wave_fps(state.cfg.lcd.wave_fps);
                    if fps > 0 {
                        let interval = Duration::from_millis(1000 / (fps as u64));
                        if last_wave_tick.elapsed() >= interval {
                            last_wave_tick = Instant::now();
                            wave_phase = (wave_phase + 0.11 * (5.0 / (fps as f32))) % 628.3185;
                            lcd_worker.submit(state.build_lcd_job(wave_phase, None, false));
                        }
                    }
                }
            }
        }

        let (tel_gen, send_ms, pkt_bytes) = lcd_worker.telemetry();
        if tel_gen != last_lcd_tel_gen {
            last_lcd_tel_gen = tel_gen;
            state.lcd_send_ms = send_ms;
            state.lcd_packet_bytes = pkt_bytes;
            snapshot_dirty = true;
        }
        let lcd_conn = lcd_worker.is_lcd_connected();
        if lcd_conn != last_lcd_connected {
            last_lcd_connected = lcd_conn;
            snapshot_dirty = true;
        }

        if snapshot_dirty
            || (motion_snapshot_pending && last_snapshot_sync.elapsed() >= Duration::from_millis(100))
        {
            sync_snapshot(
                &snapshot,
                &state,
                hid.is_some(),
                lcd_conn,
                idle_mgr.phase(),
            );
            snapshot_dirty = false;
            motion_snapshot_pending = false;
            last_snapshot_sync = Instant::now();
        }
    }

    now_playing.shutdown();
    lcd_worker.shutdown();
    turn_off_device_display(hid.as_ref());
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
    let now_playing = NowPlayingMonitor::spawn(Arc::clone(&shutdown));

    let _ipc = spawn_ipc_server(
        cli.ipc_port,
        Arc::clone(&snapshot),
        tx.clone(),
        axes_bus.clone(),
        now_playing.reader(),
        Arc::clone(&shutdown),
    )?;
    println!("IPC & LCD Widget API listening on http://127.0.0.1:{}", cli.ipc_port);

    if cli.no_tray {
        run_daemon_loop(config_path, cfg, snapshot, axes_bus, rx, now_playing, shutdown)?;
    } else {
        let is_ru = cfg.language.eq_ignore_ascii_case("ru");
        let cfg_path_worker = config_path.clone();
        let worker_shutdown = Arc::clone(&shutdown);
        let worker = thread::spawn(move || {
            if let Err(e) =
                run_daemon_loop(cfg_path_worker, cfg, snapshot, axes_bus, rx, now_playing, worker_shutdown)
            {
                eprintln!("Daemon worker error: {e}");
            }
        });
        tray::run_tray_loop(&config_path, tx, shutdown, is_ru)?;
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
        state.active_process = Some("WturVal.exe".to_string());
        assert!(state.is_gui_focused());
        state.active_process = Some("Plasticity.exe".to_string());
        assert!(!state.is_gui_focused());
    }

    #[test]
    fn test_gui_focus_preserves_active_profile() {
        let mut state = super::DaemonState::new(
            std::path::PathBuf::from("test.toml"),
            wturval_core::config::AppConfig::default_starter(),
        );
        assert!(state.on_foreground_process("Plasticity.exe"));
        assert_eq!(state.profile_mut_and_layer().0.name, "Plasticity");

        assert!(!state.on_foreground_process("wturval-gui.exe"));
        assert!(state.is_gui_focused());
        assert_eq!(state.profile_mut_and_layer().0.name, "Plasticity");

        assert!(!state.on_foreground_process("Plasticity.exe"));
        assert!(!state.is_gui_focused());
        assert_eq!(state.profile_mut_and_layer().0.name, "Plasticity");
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

    #[test]
    fn test_action_allowed_while_gui_focused() {
        use wturval_core::config::Action;
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleLockRotation));
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleLockTranslation));
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleDominantAxis));
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleLed));
        assert!(super::action_allowed_while_gui_focused(&Action::CycleSpeed));
        assert!(super::action_allowed_while_gui_focused(&Action::NextLayer));
        assert!(super::action_allowed_while_gui_focused(&Action::SwitchLayer { index: 1 }));
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleGlobalLayer { index: 1 }));
        assert!(super::action_allowed_while_gui_focused(&Action::ToggleLcdMode {
            mode: wturval_core::config::LcdMode::Media
        }));
        assert!(super::action_allowed_while_gui_focused(&Action::CycleLcdMode));
        assert!(!super::action_allowed_while_gui_focused(&Action::Key {
            key: "Tab".to_string()
        }));
        assert!(!super::action_allowed_while_gui_focused(&Action::Combo {
            keys: vec!["Ctrl".to_string(), "C".to_string()]
        }));
        assert!(!super::action_allowed_while_gui_focused(&Action::None));
    }

    #[test]
    fn test_should_pause_waves_on_os_input() {
        let mut state = super::DaemonState::new(
            std::path::PathBuf::from("test.toml"),
            wturval_core::config::AppConfig::default_starter(),
        );
        // Starts on Desktop (Emulate2d) -> OS mouse/keyboard must not pause waves
        assert!(!state.should_pause_waves_on_os_input());
        // Switch to Plasticity (Native3d) -> OS input pauses waves
        state.on_foreground_process("Plasticity.exe");
        assert!(state.should_pause_waves_on_os_input());
        // Focusing GUI keeps Plasticity active but disables OS-input wave pause while looking at GUI
        state.on_foreground_process("wturval-gui.exe");
        assert!(!state.should_pause_waves_on_os_input());
        // Returning to Plasticity re-enables OS-input wave pause
        state.on_foreground_process("Plasticity.exe");
        assert!(state.should_pause_waves_on_os_input());
    }

    #[test]
    fn test_clamp_wave_fps() {
        assert_eq!(super::clamp_wave_fps(0), 0);
        assert_eq!(super::clamp_wave_fps(3), 3);
        assert_eq!(super::clamp_wave_fps(5), 5);
        assert_eq!(super::clamp_wave_fps(12), 5);
        assert_eq!(super::clamp_wave_fps(255), 5);
    }

    #[test]
    fn test_media_resume_uses_3s_puck_cooldown() {
        assert!(!super::should_resume_media(std::time::Duration::from_millis(2999)));
        assert!(super::should_resume_media(std::time::Duration::from_secs(3)));
        assert!(super::should_resume_media(std::time::Duration::from_secs(10)));
    }

    #[test]
    fn test_clamp_media_fps_and_job_cooldowns() {
        assert_eq!(super::clamp_media_fps(0), 1);
        assert_eq!(super::clamp_media_fps(12), 12);
        assert_eq!(super::clamp_media_fps(30), 12);

        let media_job = super::LcdJob {
            kind: super::LcdJobKind::RenderNowPlaying {
                view: Box::default(),
                soft_brightness: 0.5,
            },
            urgent: false,
            conn_gen: 0,
        };
        assert_eq!(media_job.min_cooldown(), super::MIN_MEDIA_LCD_COOLDOWN);

        let urgent_media = super::LcdJob {
            kind: super::LcdJobKind::RenderNowPlaying {
                view: Box::default(),
                soft_brightness: 0.5,
            },
            urgent: true,
            conn_gen: 0,
        };
        assert_eq!(urgent_media.min_cooldown(), super::MIN_URGENT_LCD_COOLDOWN);
    }

    #[test]
    fn test_toggle_global_layer_overlay_and_foolproof_exit() {
        let mut cfg = wturval_core::config::AppConfig::default_starter();
        let mut layer2 = cfg.profiles[0].layers[0].clone();
        layer2.name = "OBS / Media".to_string();
        cfg.profiles[0].layers.push(layer2);
        cfg.profiles[0].axis.deadzone = 0.11;
        cfg.profiles[1].inherit_curve = true;
        cfg.profiles[1].inherit_axes = false;
        cfg.profiles[1].axis.global_speed = 1.6;

        let mut state = super::DaemonState::new(std::path::PathBuf::from("test.toml"), cfg);
        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lcd_worker = super::LcdWorker::spawn(std::sync::Arc::clone(&shutdown));
        let input = super::InputEmulator::new();
        let now_playing = super::NowPlayingMonitor::spawn(std::sync::Arc::clone(&shutdown));

        // Switch to Plasticity
        assert!(state.on_foreground_process("Plasticity.exe"));
        assert_eq!(state.profile_mut_and_layer().0.name, "Plasticity");

        let osd = crate::osd::OsdNotifier::spawn(std::sync::Arc::clone(&shutdown));

        // ToggleGlobalLayer(1) enters Global Layer 2 overlay while keeping Plasticity 6DoF
        super::handle_action(
            &wturval_core::config::Action::ToggleGlobalLayer { index: 1 },
            &mut state,
            &input,
            None,
            &lcd_worker,
            0.0,
            &now_playing,
            &osd,
        );
        assert_eq!(state.global_overlay_layer, Some(1));
        let ov_osd = super::layer_osd_request(&state);
        assert!(ov_osd.is_global_overlay);
        assert_eq!(ov_osd.badge, "GLOBAL");
        assert!(ov_osd.layer.starts_with("Global: "));

        let eff = state.effective_axis_cfg();
        assert!((eff.deadzone - 0.11).abs() < 1e-6);
        assert!((eff.global_speed - 1.6).abs() < 1e-6);

        // Foolproof exit via NextLayer returns to Plasticity layer 0 without advancing layer_idx
        super::handle_action(
            &wturval_core::config::Action::NextLayer,
            &mut state,
            &input,
            None,
            &lcd_worker,
            0.0,
            &now_playing,
            &osd,
        );
        assert_eq!(state.global_overlay_layer, None);
        assert_eq!(state.layer_idx, 0);
        let norm_osd = super::layer_osd_request(&state);
        assert!(!norm_osd.is_global_overlay);
        assert_eq!(norm_osd.profile, "Plasticity");

        // On Global profile itself, ToggleGlobalLayer switches layer_idx directly
        assert!(state.on_foreground_process("notepad.exe"));
        super::handle_action(
            &wturval_core::config::Action::ToggleGlobalLayer { index: 1 },
            &mut state,
            &input,
            None,
            &lcd_worker,
            0.0,
            &now_playing,
            &osd,
        );
        assert_eq!(state.global_overlay_layer, None);
        assert_eq!(state.layer_idx, 1);

        shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
        now_playing.shutdown();
        lcd_worker.shutdown();
    }

    #[test]
    fn test_wake_idle_for_ipc_resets_sleeping_to_active() {
        let t0 = std::time::Instant::now();
        let cfg = wturval_core::config::AppConfig::default_starter();
        let mut state = super::DaemonState::new(std::path::PathBuf::from("test.toml"), cfg);
        let mut idle_mgr = crate::idle::IdleManager::new(t0, &state.cfg.screensaver);
        let lcd_cfg = wturval_core::config::LcdConfig {
            idle_sleep_secs: 10,
            ..Default::default()
        };
        let tr = idle_mgr.tick(
            t0 + std::time::Duration::from_secs(15),
            &lcd_cfg,
            &state.cfg.screensaver,
        );
        assert!(matches!(tr, crate::idle::IdleTransition::EnterSleep { .. }));
        assert_eq!(idle_mgr.phase(), crate::idle::IdlePhase::Sleeping);

        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let now_playing = crate::now_playing::NowPlayingMonitor::spawn(std::sync::Arc::clone(&shutdown));
        let mut media_player = None;
        super::wake_idle_for_ipc(
            &mut idle_mgr,
            &mut state,
            &mut media_player,
            &now_playing,
            t0 + std::time::Duration::from_secs(16),
        );
        assert_eq!(idle_mgr.phase(), crate::idle::IdlePhase::Active);
        shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
        now_playing.shutdown();
    }

    #[test]
    fn test_gui_context_sync_and_elevated_window_focus() {
        let mut cfg = wturval_core::config::AppConfig::default_starter();
        let layer2 = wturval_core::config::LayerConfig {
            name: "Layer 2".to_string(),
            ..Default::default()
        };
        cfg.profiles[0].layers.push(layer2);
        let mut state = super::DaemonState::new(std::path::PathBuf::from("test.toml"), cfg);

        // 1. Focused on 1-layer Blender
        assert!(state.on_foreground_process("blender.exe"));
        let blender_idx = state.profile_idx;
        assert_eq!(state.cfg.profiles[blender_idx].name, "Blender");

        // While Blender is focused, apply_gui_context is ignored
        assert!(!state.apply_gui_context(0, 0));
        assert_eq!(state.profile_idx, blender_idx);

        // 2. Switch to WturVal GUI and sync context to 2-layer Global
        assert!(!state.on_foreground_process("wturval-gui.exe"));
        assert!(state.is_gui_focused());
        assert!(state.apply_gui_context(0, 0));
        assert_eq!(state.profile_idx, 0);
        assert_eq!(state.layer_idx, 0);

        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lcd_worker = super::LcdWorker::spawn(std::sync::Arc::clone(&shutdown));
        let now_playing = crate::now_playing::NowPlayingMonitor::spawn(std::sync::Arc::clone(&shutdown));
        let osd = crate::osd::OsdNotifier::spawn(std::sync::Arc::clone(&shutdown));
        let input = crate::input::InputEmulator::new();

        super::handle_action(
            &wturval_core::config::Action::NextLayer,
            &mut state,
            &input,
            None,
            &lcd_worker,
            0.0,
            &now_playing,
            &osd,
        );
        assert_eq!(state.layer_idx, 1);

        // 3. Elevated window clears sticky GUI focus and switches back to Global
        state.on_foreground_process("<elevated>");
        assert!(!state.is_gui_focused());
        assert_eq!(state.profile_idx, 0);

        shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
        now_playing.shutdown();
        lcd_worker.shutdown();
    }
}
