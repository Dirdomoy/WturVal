use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use wturval_core::lcd_render::{MediaPlaybackState, NowPlayingView};

pub const SPECTRUM_BANDS: usize = 24;

/// Computes 24 log-spaced Goertzel spectrum bars (60 Hz .. min(12 kHz, 0.45*Fs))
/// from a mono f32 audio window and returns `(bars, has_audio_signal)`.
pub fn compute_spectrum_bars(samples: &[f32], sample_rate: u32) -> ([f32; SPECTRUM_BANDS], bool) {
    let mut bars = [0.0f32; SPECTRUM_BANDS];
    if samples.len() < 32 || sample_rate == 0 {
        return (bars, false);
    }

    let n = samples.len();
    let mut sum_sq = 0.0f32;
    for &s in samples {
        sum_sq += s * s;
    }
    let rms = (sum_sq / (n as f32)).sqrt();
    if rms < 1e-4 {
        return (bars, false);
    }

    // Apply Hann window into a small stack/heap buffer.
    let mut windowed = Vec::with_capacity(n);
    let denom = (n - 1).max(1) as f32;
    let mut win_sum = 0.0f32;
    for (i, &s) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (TAU * (i as f32) / denom).cos());
        windowed.push(s * w);
        win_sum += w;
    }
    let norm = win_sum.max(1.0) * 0.5;

    let f_min = 60.0f32;
    let f_max = (sample_rate as f32 * 0.45).min(12_000.0).max(f_min + 100.0);
    let ratio = f_max / f_min;

    for (b, slot) in bars.iter_mut().enumerate() {
        let t = (b as f32) / ((SPECTRUM_BANDS - 1) as f32);
        let freq = f_min * ratio.powf(t);
        let omega = TAU * freq / (sample_rate as f32);
        let coeff = 2.0 * omega.cos();

        let mut q0;
        let mut q1 = 0.0f32;
        let mut q2 = 0.0f32;
        for &x in &windowed {
            q0 = coeff * q1 - q2 + x;
            q2 = q1;
            q1 = q0;
        }
        let mag_sq = (q1 * q1 + q2 * q2 - q1 * q2 * coeff).max(0.0);
        let mag = mag_sq.sqrt() / norm;
        let tilt = 1.0 + 0.6 * t;
        let db = 20.0 * (mag * tilt).max(1e-6).log10();
        *slot = ((db + 56.0) / 48.0).clamp(0.0, 1.0);
    }

    let has_sig = bars.iter().any(|&b| b >= 0.06);
    (bars, has_sig)
}

/// Computes live SMTC playback position from `raw_pos_ms`, `LastUpdatedTime` (100ns FILETIME),
/// current time (100ns FILETIME), and `playback_rate`.
pub fn compute_smtc_position_ms(
    raw_pos_ms: u64,
    duration_ms: u64,
    status: MediaPlaybackState,
    last_updated_100ns: i64,
    now_100ns: i64,
    playback_rate: f64,
) -> u64 {
    let mut pos = raw_pos_ms;
    if status == MediaPlaybackState::Playing
        && last_updated_100ns > 0
        && now_100ns > last_updated_100ns
    {
        let elapsed_ms = ((now_100ns - last_updated_100ns) / 10_000) as u64;
        let rate = if playback_rate.is_finite() && playback_rate > 0.0 && playback_rate <= 4.0 {
            playback_rate
        } else {
            1.0
        };
        pos = pos.saturating_add(((elapsed_ms as f64) * rate).round() as u64);
    }
    if duration_ms > 0 {
        pos.min(duration_ms)
    } else {
        pos
    }
}

/// Returns true if an audio endpoint name is a microphone / mic-monitor device
/// that should be ignored when auto-selecting a render endpoint for loopback.
pub fn is_microphone_endpoint_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("microphone")
        || name.to_lowercase().contains("микрофон")
        || low.contains("headset mic")
        || low.contains("mic in")
}

/// Smooths spectrum bars with fast attack (0.65) and smooth decay (0.72).
pub fn smooth_bars(prev: &mut [f32; SPECTRUM_BANDS], target: &[f32; SPECTRUM_BANDS]) {
    for (p, &t) in prev.iter_mut().zip(target.iter()) {
        let next = if t >= *p {
            *p * 0.35 + t * 0.65
        } else {
            *p * 0.72 + t * 0.28
        };
        *p = if next < 0.015 { 0.0 } else { next.clamp(0.0, 1.0) };
    }
}

struct SharedNowPlaying {
    title: String,
    artist: String,
    album: String,
    status: MediaPlaybackState,
    position_ms: u64,
    duration_ms: u64,
    playback_rate: f64,
    position_updated_at: Option<Instant>,
    cover_rgba: Option<Arc<(u32, u32, Vec<u8>)>>,
    bars: [f32; SPECTRUM_BANDS],
    has_audio_signal: bool,
}

impl Default for SharedNowPlaying {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            status: MediaPlaybackState::Stopped,
            position_ms: 0,
            duration_ms: 0,
            playback_rate: 1.0,
            position_updated_at: None,
            cover_rgba: None,
            bars: [0.0; SPECTRUM_BANDS],
            has_audio_signal: false,
        }
    }
}

pub struct NowPlayingMonitor {
    active: Arc<AtomicBool>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    shared: Arc<Mutex<SharedNowPlaying>>,
    handles: Vec<thread::JoinHandle<()>>,
}

impl NowPlayingMonitor {
    #[cfg(windows)]
    pub fn spawn(shutdown: Arc<AtomicBool>) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let shared = Arc::new(Mutex::new(SharedNowPlaying::default()));

        let h_smtc = win_impl::spawn_smtc_thread(
            Arc::clone(&active),
            Arc::clone(&gate),
            Arc::clone(&shared),
            Arc::clone(&shutdown),
        );
        let h_wasapi = win_impl::spawn_wasapi_thread(
            Arc::clone(&active),
            Arc::clone(&gate),
            Arc::clone(&shared),
            Arc::clone(&shutdown),
        );

        Self {
            active,
            gate,
            shared,
            handles: vec![h_smtc, h_wasapi],
        }
    }

    #[cfg(not(windows))]
    pub fn spawn(_shutdown: Arc<AtomicBool>) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            gate: Arc::new((Mutex::new(false), Condvar::new())),
            shared: Arc::new(Mutex::new(SharedNowPlaying::default())),
            handles: Vec::new(),
        }
    }

    pub fn set_active(&self, enabled: bool) {
        let prev = self.active.swap(enabled, Ordering::AcqRel);
        if prev != enabled {
            let (lock, cv) = &*self.gate;
            if let Ok(mut g) = lock.lock() {
                *g = enabled;
                cv.notify_all();
            }
        }
    }

    pub fn reader(&self) -> NowPlayingReader {
        NowPlayingReader {
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn snapshot(&self) -> NowPlayingView {
        self.reader().snapshot()
    }

    pub fn shutdown(mut self) {
        self.set_active(false);
        self.gate.1.notify_all();
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

#[derive(Clone)]
pub struct NowPlayingReader {
    shared: Arc<Mutex<SharedNowPlaying>>,
}

impl NowPlayingReader {
    pub fn snapshot(&self) -> NowPlayingView {
        let Ok(g) = self.shared.lock() else {
            return NowPlayingView::default();
        };
        let mut pos = g.position_ms;
        if g.status == MediaPlaybackState::Playing {
            if let Some(t0) = g.position_updated_at {
                let rate = if g.playback_rate.is_finite() && g.playback_rate > 0.0 && g.playback_rate <= 4.0 {
                    g.playback_rate
                } else {
                    1.0
                };
                pos = pos.saturating_add(((t0.elapsed().as_millis() as f64) * rate).round() as u64);
                if g.duration_ms > 0 {
                    pos = pos.min(g.duration_ms);
                }
            }
        }
        NowPlayingView {
            title: g.title.clone(),
            artist: g.artist.clone(),
            album: g.album.clone(),
            status: g.status,
            position_ms: pos,
            duration_ms: g.duration_ms,
            cover_rgba: g.cover_rgba.clone(),
            bars: g.bars,
            has_audio_signal: g.has_audio_signal,
        }
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ffi::c_void;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::core::GUID;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::STGM_READ;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{DataReader, InputStreamOptions};
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eConsole, eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDevice,
        IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use wturval_core::lcd_render::decode_cover_mosaic_rgba;

    struct ComGuard;
    impl ComGuard {
        fn init_mta() -> Self {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            Self
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    struct CoMemGuard(*mut WAVEFORMATEX);
    impl Drop for CoMemGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CoTaskMemFree(Some(self.0.cast::<c_void>()));
                }
            }
        }
    }

    fn wait_until_active(
        active: &AtomicBool,
        gate: &(Mutex<bool>, Condvar),
        shutdown: &AtomicBool,
    ) -> bool {
        let (lock, cv) = gate;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        while !active.load(Ordering::Acquire) && !shutdown.load(Ordering::Relaxed) {
            guard = match cv.wait_timeout(guard, Duration::from_millis(250)) {
                Ok((g, _)) => g,
                Err(_) => return false,
            };
        }
        !shutdown.load(Ordering::Relaxed)
    }

    fn map_status(s: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> MediaPlaybackState {
        if s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            MediaPlaybackState::Playing
        } else if s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
            MediaPlaybackState::Paused
        } else {
            MediaPlaybackState::Stopped
        }
    }

    fn pick_best_session(
        mgr: &GlobalSystemMediaTransportControlsSessionManager,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        let current = mgr.GetCurrentSession().ok();
        if let Some(ref cur) = current {
            if let Ok(info) = cur.GetPlaybackInfo() {
                if let Ok(st) = info.PlaybackStatus() {
                    if st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                        return current;
                    }
                }
            }
        }
        if let Ok(list) = mgr.GetSessions() {
            let count = list.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(sess) = list.GetAt(i) {
                    if let Ok(info) = sess.GetPlaybackInfo() {
                        if let Ok(st) = info.PlaybackStatus() {
                            if st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                                return Some(sess);
                            }
                        }
                    }
                }
            }
        }
        current
    }

    fn read_thumbnail_mosaic(
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<Arc<(u32, u32, Vec<u8>)>> {
        let thumb_ref = props.Thumbnail().ok()?;
        let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        reader.SetInputStreamOptions(InputStreamOptions::ReadAhead).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
        if loaded == 0 {
            return None;
        }
        let mut buf = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut buf).ok()?;
        decode_cover_mosaic_rgba(&buf, 50)
    }

    pub fn spawn_smtc_thread(
        active: Arc<AtomicBool>,
        gate: Arc<(Mutex<bool>, Condvar)>,
        shared: Arc<Mutex<SharedNowPlaying>>,
        shutdown: Arc<AtomicBool>,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            type TrackKey = (String, String, String);
            type RawAnchor = (Option<TrackKey>, MediaPlaybackState, u64);
            let _com = ComGuard::init_mta();
            let mut cached_key: Option<TrackKey> = None;
            let mut cached_cover: Option<Arc<(u32, u32, Vec<u8>)>> = None;
            let mut cover_attempts: u8 = 0;
            let mut last_raw_anchor: Option<RawAnchor> = None;

            while !shutdown.load(Ordering::Relaxed) {
                if !wait_until_active(&active, &gate, &shutdown) {
                    break;
                }

                let mgr_res = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .and_then(|op| op.join());
                if let Ok(mgr) = mgr_res {
                    if let Some(sess) = pick_best_session(&mgr) {
                        let pb_info = sess.GetPlaybackInfo().ok();
                        let status = pb_info
                            .as_ref()
                            .and_then(|p| p.PlaybackStatus().ok())
                            .map(map_status)
                            .unwrap_or(MediaPlaybackState::Stopped);
                        let playback_rate = pb_info
                            .as_ref()
                            .and_then(|p| p.PlaybackRate().ok())
                            .and_then(|r| r.Value().ok())
                            .filter(|&r| r.is_finite() && r > 0.0 && r <= 4.0)
                            .unwrap_or(1.0);

                        let timeline = sess.GetTimelineProperties().ok();
                        let pos_ms = timeline
                            .as_ref()
                            .and_then(|t| t.Position().ok())
                            .map(|ts| (ts.Duration.max(0) as u64) / 10_000)
                            .unwrap_or(0);
                        let dur_ms = timeline
                            .as_ref()
                            .and_then(|t| t.EndTime().ok())
                            .map(|ts| (ts.Duration.max(0) as u64) / 10_000)
                            .unwrap_or(0);
                        let last_updated_100ns = timeline
                            .as_ref()
                            .and_then(|t| t.LastUpdatedTime().ok())
                            .map(|dt| dt.UniversalTime)
                            .unwrap_or(0);
                        let now_100ns = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000i64)
                            .unwrap_or(0);
                        let effective_pos_ms = compute_smtc_position_ms(
                            pos_ms,
                            dur_ms,
                            status,
                            last_updated_100ns,
                            now_100ns,
                            playback_rate,
                        );

                        if let Ok(props) = sess.TryGetMediaPropertiesAsync().and_then(|op| op.join()) {
                            let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
                            let artist = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
                            let album = props.AlbumTitle().map(|s| s.to_string_lossy()).unwrap_or_default();
                            let key = (title.clone(), artist.clone(), album.clone());
                            if cached_key.as_ref() != Some(&key) {
                                cached_cover = read_thumbnail_mosaic(&props);
                                cached_key = Some(key.clone());
                                cover_attempts = 1;
                            } else if cached_cover.is_none() && cover_attempts < 15 {
                                cached_cover = read_thumbnail_mosaic(&props);
                                cover_attempts = cover_attempts.saturating_add(1);
                            }

                            let cur_anchor = (Some(key), status, pos_ms);
                            let keep_local_clock = last_updated_100ns <= 0
                                && status == MediaPlaybackState::Playing
                                && last_raw_anchor.as_ref() == Some(&cur_anchor);
                            last_raw_anchor = Some(cur_anchor);

                            if let Ok(mut g) = shared.lock() {
                                g.title = title;
                                g.artist = artist;
                                g.album = album;
                                g.status = status;
                                g.duration_ms = dur_ms;
                                g.playback_rate = playback_rate;
                                if !keep_local_clock {
                                    g.position_ms = effective_pos_ms;
                                    g.position_updated_at = Some(Instant::now());
                                }
                                g.cover_rgba = cached_cover.clone();
                            }
                        } else {
                            let cur_anchor = (cached_key.clone(), status, pos_ms);
                            let keep_local_clock = last_updated_100ns <= 0
                                && status == MediaPlaybackState::Playing
                                && last_raw_anchor.as_ref() == Some(&cur_anchor);
                            last_raw_anchor = Some(cur_anchor);

                            if let Ok(mut g) = shared.lock() {
                                g.status = status;
                                g.duration_ms = dur_ms;
                                g.playback_rate = playback_rate;
                                if !keep_local_clock {
                                    g.position_ms = effective_pos_ms;
                                    g.position_updated_at = Some(Instant::now());
                                }
                            }
                        }
                    } else {
                        cached_key = None;
                        cached_cover = None;
                        last_raw_anchor = None;
                        if let Ok(mut g) = shared.lock() {
                            g.title.clear();
                            g.artist.clear();
                            g.album.clear();
                            g.status = MediaPlaybackState::Stopped;
                            g.position_ms = 0;
                            g.duration_ms = 0;
                            g.position_updated_at = None;
                            g.cover_rgba = None;
                        }
                    }
                }

                thread::sleep(Duration::from_millis(350));
            }
        })
    }

    #[derive(Clone, Copy)]
    enum SampleFormat {
        Float32,
        Pcm16,
        Pcm24,
        Pcm32,
    }

    fn inspect_mix_format(fmt_ptr: *const WAVEFORMATEX) -> Option<(u32, usize, SampleFormat)> {
        if fmt_ptr.is_null() {
            return None;
        }
        const WAVE_FORMAT_PCM: u16 = 1;
        const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
        const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
        const SUBTYPE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
        const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

        let wf = unsafe { &*fmt_ptr };
        let channels = wf.nChannels.max(1) as usize;
        let sample_rate = wf.nSamplesPerSec.max(8000);
        let bits = wf.wBitsPerSample;

        let sample_fmt = match wf.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT if bits == 32 => SampleFormat::Float32,
            WAVE_FORMAT_PCM if bits == 16 => SampleFormat::Pcm16,
            WAVE_FORMAT_PCM if bits == 24 => SampleFormat::Pcm24,
            WAVE_FORMAT_PCM if bits == 32 => SampleFormat::Pcm32,
            WAVE_FORMAT_EXTENSIBLE => {
                let ext = unsafe { &*fmt_ptr.cast::<WAVEFORMATEXTENSIBLE>() };
                let sub = unsafe { std::ptr::read_unaligned(std::ptr::addr_of!(ext.SubFormat)) };
                if sub == SUBTYPE_FLOAT && bits == 32 {
                    SampleFormat::Float32
                } else if sub == SUBTYPE_PCM && bits == 16 {
                    SampleFormat::Pcm16
                } else if sub == SUBTYPE_PCM && bits == 24 {
                    SampleFormat::Pcm24
                } else if sub == SUBTYPE_PCM && bits == 32 {
                    SampleFormat::Pcm32
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        Some((sample_rate, channels, sample_fmt))
    }

    fn device_id_string(dev: &IMMDevice) -> String {
        let Ok(pwstr) = (unsafe { dev.GetId() }) else {
            return String::new();
        };
        let s = unsafe { pwstr.to_string().unwrap_or_default() };
        unsafe {
            CoTaskMemFree(Some(pwstr.0.cast()));
        }
        s
    }

    fn device_friendly_name(dev: &IMMDevice) -> String {
        const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
            fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            pid: 14,
        };
        let Ok(store) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else {
            return String::new();
        };
        let Ok(val) = (unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) }) else {
            return String::new();
        };
        val.to_string()
    }

    fn pick_active_render_endpoint(
        enumerator: &IMMDeviceEnumerator,
    ) -> windows::core::Result<(IMMDevice, String, f32)> {
        let mut best: Option<(IMMDevice, f32)> = None;
        if let Ok(collection) = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        {
            let count = unsafe { collection.GetCount() }.unwrap_or(0);
            for i in 0..count {
                if let Ok(dev) = unsafe { collection.Item(i) } {
                    let name = device_friendly_name(&dev);
                    if is_microphone_endpoint_name(&name) {
                        continue;
                    }
                    let peak = unsafe {
                        dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                            .and_then(|m| m.GetPeakValue())
                            .unwrap_or(0.0)
                    };
                    if peak > 0.0005 && best.as_ref().is_none_or(|(_, bp)| peak > *bp) {
                        best = Some((dev, peak));
                    }
                }
            }
        }
        if let Some((dev, peak)) = best {
            let id = device_id_string(&dev);
            return Ok((dev, id, peak));
        }
        let def = unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))?
        };
        let id = device_id_string(&def);
        Ok((def, id, 0.0))
    }

    fn run_wasapi_loopback_session(
        active: &AtomicBool,
        shared: &Mutex<SharedNowPlaying>,
        shutdown: &AtomicBool,
    ) -> windows::core::Result<()> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let (device, current_id, _) = pick_active_render_endpoint(&enumerator)?;
        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let fmt_ptr = unsafe { audio_client.GetMixFormat()? };
        let _fmt_guard = CoMemGuard(fmt_ptr);

        let Some((sample_rate, channels, sample_fmt)) = inspect_mix_format(fmt_ptr) else {
            thread::sleep(Duration::from_millis(500));
            return Ok(());
        };

        unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000, // 100 ms buffer in 100ns units
                0,
                fmt_ptr,
                None,
            )?;
        }
        let capture: IAudioCaptureClient = unsafe { audio_client.GetService()? };
        unsafe { audio_client.Start()? };

        let mut ring = Vec::<f32>::with_capacity(512);
        let mut smoothed = [0.0f32; SPECTRUM_BANDS];
        let mut last_signal_at = Instant::now() - Duration::from_secs(10);
        let mut last_probe_at = Instant::now();

        while active.load(Ordering::Acquire) && !shutdown.load(Ordering::Relaxed) {
            let mut got_audio = false;
            loop {
                let pkt_frames = unsafe { capture.GetNextPacketSize()? };
                if pkt_frames == 0 {
                    break;
                }
                let mut data_ptr = std::ptr::null_mut::<u8>();
                let mut frames_read = 0u32;
                let mut flags = 0u32;
                unsafe {
                    capture.GetBuffer(&mut data_ptr, &mut frames_read, &mut flags, None, None)?;
                }
                let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                if !silent && frames_read > 0 {
                    got_audio = true;
                    let total_frames = frames_read as usize;
                    match sample_fmt {
                        SampleFormat::Float32 => {
                            let slice = unsafe {
                                std::slice::from_raw_parts(
                                    data_ptr.cast::<f32>(),
                                    total_frames * channels,
                                )
                            };
                            for frame in slice.chunks_exact(channels) {
                                let mono = frame.iter().sum::<f32>() / (channels as f32);
                                ring.push(mono);
                            }
                        }
                        SampleFormat::Pcm16 => {
                            let slice = unsafe {
                                std::slice::from_raw_parts(
                                    data_ptr.cast::<i16>(),
                                    total_frames * channels,
                                )
                            };
                            for frame in slice.chunks_exact(channels) {
                                let mono = frame
                                    .iter()
                                    .map(|&s| (s as f32) / 32768.0)
                                    .sum::<f32>()
                                    / (channels as f32);
                                ring.push(mono);
                            }
                        }
                        SampleFormat::Pcm24 => {
                            let bytes = unsafe {
                                std::slice::from_raw_parts(data_ptr, total_frames * channels * 3)
                            };
                            for frame in bytes.chunks_exact(channels * 3) {
                                let mono = frame
                                    .as_chunks::<3>()
                                    .0
                                    .iter()
                                    .map(|c| {
                                        let raw = (c[0] as i32)
                                            | ((c[1] as i32) << 8)
                                            | (((c[2] as i8) as i32) << 16);
                                        (raw as f32) / 8_388_608.0
                                    })
                                    .sum::<f32>()
                                    / (channels as f32);
                                ring.push(mono);
                            }
                        }
                        SampleFormat::Pcm32 => {
                            let slice = unsafe {
                                std::slice::from_raw_parts(
                                    data_ptr.cast::<i32>(),
                                    total_frames * channels,
                                )
                            };
                            for frame in slice.chunks_exact(channels) {
                                let mono = frame
                                    .iter()
                                    .map(|&s| (s as f32) / 2_147_483_648.0)
                                    .sum::<f32>()
                                    / (channels as f32);
                                ring.push(mono);
                            }
                        }
                    }
                    if ring.len() > 512 {
                        let excess = ring.len() - 512;
                        ring.drain(0..excess);
                    }
                }
                unsafe { capture.ReleaseBuffer(frames_read)? };
            }

            if got_audio && ring.len() >= 128 {
                let (target, has_sig) = compute_spectrum_bars(&ring, sample_rate);
                smooth_bars(&mut smoothed, &target);
                if has_sig {
                    last_signal_at = Instant::now();
                }
            } else {
                smooth_bars(&mut smoothed, &[0.0; SPECTRUM_BANDS]);
            }

            let has_audio_signal = last_signal_at.elapsed() < Duration::from_millis(1500);
            if let Ok(mut g) = shared.lock() {
                g.bars = smoothed;
                g.has_audio_signal = has_audio_signal;
            }

            if last_signal_at.elapsed() >= Duration::from_millis(1000)
                && last_probe_at.elapsed() >= Duration::from_millis(1000)
            {
                last_probe_at = Instant::now();
                if let Ok((_, best_id, best_peak)) = pick_active_render_endpoint(&enumerator) {
                    if best_peak > 0.0008 && !best_id.is_empty() && best_id != current_id {
                        break;
                    }
                }
            }

            thread::sleep(Duration::from_millis(25));
        }

        let _ = unsafe { audio_client.Stop() };
        if let Ok(mut g) = shared.lock() {
            g.bars = [0.0; SPECTRUM_BANDS];
            g.has_audio_signal = false;
        }
        Ok(())
    }

    pub fn spawn_wasapi_thread(
        active: Arc<AtomicBool>,
        gate: Arc<(Mutex<bool>, Condvar)>,
        shared: Arc<Mutex<SharedNowPlaying>>,
        shutdown: Arc<AtomicBool>,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let _com = ComGuard::init_mta();
            while !shutdown.load(Ordering::Relaxed) {
                if !wait_until_active(&active, &gate, &shutdown) {
                    break;
                }
                if let Err(e) = run_wasapi_loopback_session(&active, &shared, &shutdown) {
                    eprintln!("[MEDIA] WASAPI loopback session ended: {e:?}");
                    if let Ok(mut g) = shared.lock() {
                        g.bars = [0.0; SPECTRUM_BANDS];
                        g.has_audio_signal = false;
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spectrum_detects_sine_wave_peak() {
        let sr = 48_000u32;
        let len = 512usize;
        let low_tone: Vec<f32> = (0..len)
            .map(|i| 0.5 * (TAU * 440.0 * (i as f32) / (sr as f32)).sin())
            .collect();
        let high_tone: Vec<f32> = (0..len)
            .map(|i| 0.5 * (TAU * 4000.0 * (i as f32) / (sr as f32)).sin())
            .collect();

        let (low_bars, low_sig) = compute_spectrum_bars(&low_tone, sr);
        let (high_bars, high_sig) = compute_spectrum_bars(&high_tone, sr);
        assert!(low_sig);
        assert!(high_sig);

        let low_peak = low_bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap();
        let high_peak = high_bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap();
        assert!(
            low_peak < high_peak,
            "440 Hz peak band ({low_peak}) should be lower than 4 kHz peak band ({high_peak})"
        );

        let silence = vec![0.0f32; len];
        let (silent_bars, silent_sig) = compute_spectrum_bars(&silence, sr);
        assert!(!silent_sig);
        assert!(silent_bars.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn test_smooth_bars_attack_and_decay() {
        let mut bars = [0.0f32; SPECTRUM_BANDS];
        let mut target = [0.0f32; SPECTRUM_BANDS];
        target[0] = 1.0;
        smooth_bars(&mut bars, &target);
        assert!((bars[0] - 0.65).abs() < 1e-4);

        smooth_bars(&mut bars, &[0.0; SPECTRUM_BANDS]);
        assert!(bars[0] < 0.65 && bars[0] > 0.4);
    }

    #[test]
    fn test_smtc_position_extrapolates_from_last_updated_time() {
        let raw_pos_ms = 10_000u64;
        let duration_ms = 1_200_000u64; // 20:00
        let t0 = 133_000_000_000_000_000i64;
        // 14m 50s later -> 10s + 890s = 900s = 15:00
        let now = t0 + 890_000 * 10_000;
        assert_eq!(
            compute_smtc_position_ms(raw_pos_ms, duration_ms, MediaPlaybackState::Playing, t0, now, 1.0),
            900_000
        );
        // At 1.5x speed, clamps to duration_ms
        assert_eq!(
            compute_smtc_position_ms(raw_pos_ms, duration_ms, MediaPlaybackState::Playing, t0, now, 1.5),
            duration_ms
        );
        // Paused does not advance past raw_pos_ms
        assert_eq!(
            compute_smtc_position_ms(raw_pos_ms, duration_ms, MediaPlaybackState::Paused, t0, now, 1.0),
            raw_pos_ms
        );
    }

    #[test]
    fn test_is_microphone_endpoint_name() {
        assert!(is_microphone_endpoint_name(
            "SteelSeries Sonar - Microphone (SteelSeries Sonar Virtual Audio Device)"
        ));
        assert!(is_microphone_endpoint_name("Микрофон (C922 Pro Stream Webcam)"));
        assert!(!is_microphone_endpoint_name(
            "SteelSeries Sonar - Aux (SteelSeries Sonar Virtual Audio Device)"
        ));
        assert!(!is_microphone_endpoint_name(
            "SteelSeries Sonar - Media (SteelSeries Sonar Virtual Audio Device)"
        ));
    }
}
