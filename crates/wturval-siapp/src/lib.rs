#![allow(
    non_snake_case,
    non_camel_case_types,
    non_upper_case_globals,
    clippy::missing_safety_doc
)]

use std::ffi::{c_char, c_void};
use std::fs::OpenOptions;
use std::io::Write;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

// Exact SpwRetVal enum values verified from C:\Windows\System32\siappdll.dll
pub const SPW_NO_ERROR: i32 = 0;
pub const SPW_ERROR: i32 = 1;
pub const SI_BAD_HANDLE: i32 = 2;
pub const SI_BAD_ID: i32 = 3;
pub const SI_BAD_VALUE: i32 = 4;
pub const SI_IS_EVENT: i32 = 5;
pub const SI_SKIP_EVENT: i32 = 6;
pub const SI_NOT_EVENT: i32 = 7;
pub const SI_NO_BUTTON: i32 = -1;

// Exact SiEventType enum values verified from siappdll.dll / pk.node
pub const SI_BUTTON_EVENT: i32 = 1;
pub const SI_MOTION_EVENT: i32 = 2;
pub const SI_COMBO_EVENT: i32 = 3;
pub const SI_ZERO_EVENT: i32 = 4;

// SiGetEvent flag from 3DxWare SDK (verified in System32\siappdll.dll & pk.node)
pub const SI_AVERAGE_EVENTS: i32 = 1;

const DEFAULT_UDP_PORT: u16 = 38415;
// Matches 3DxWare Base.xml S80 AxisBank [-512, 511] peak per 125 Hz tick.
const S80_MAX_COUNTS: f64 = 512.0;
// Bridges wturval-core's default 1.5 curve to 3DxWare's 1.7 curve via 3D vector norm.
const CURVE_RESIDUAL_EXP: f64 = 0.2 / 1.5;
const TICK_INTERVAL: Duration = Duration::from_millis(8);
const ZERO_TIMEOUT: Duration = Duration::from_millis(150);
const SOCKET_READ_TIMEOUT: Duration = Duration::from_millis(50);
const REBIND_RETRY_DELAY: Duration = Duration::from_millis(500);

#[cfg(not(windows))]
const FALLBACK_SPW_MSG_ID: u32 = 0xC000;

/// Data export matching 3DxWare `siappdll.dll` (`AtomicI32` has identical 4-byte C `int32_t` layout).
#[no_mangle]
pub static SpwErrorVal: AtomicI32 = AtomicI32::new(SPW_NO_ERROR);

#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
pub struct SiOpenData {
    pub hwnd: isize,
    pub trans_ctl: isize,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SiOpenDataEx {
    pub hwnd: isize,
    pub trans_ctl: isize,
    pub process_id: u32,
    pub exe_file: [u16; 260],
    pub lib_flag: u64,
    pub count: i32,
    pub p_hints: usize,
}

impl Default for SiOpenDataEx {
    fn default() -> Self {
        Self {
            hwnd: 0,
            trans_ctl: 0,
            process_id: 0,
            exe_file: [0; 260],
            lib_flag: 0,
            count: 0,
            p_hints: 0,
        }
    }
}

#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
pub struct SiGetEventData {
    pub msg: u32,
    pub w_param: usize,
    pub l_param: isize,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
pub struct SiButtonData {
    pub last: u32,
    pub current: u32,
    pub pressed: u32,
    pub released: u32,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
pub struct SiSpwData {
    pub b_data: SiButtonData,
    pub m_data: [i32; 6],
    pub period: u32,
}

/// Strictly 48 bytes (`0x30`) matching the header written by `siappdll!SiGetEvent`.
/// Do not extend or zero-fill beyond 48 bytes to avoid overwriting caller stack data.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
pub struct SiSpwEvent {
    pub event_type: i32,
    pub spw_data: SiSpwData,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SiDevInfo {
    pub firmware: [u8; 128],
    pub dev_type: i32,
    pub num_buttons: i32,
    pub num_degrees: i32,
    pub can_beep: i32,
    pub major_version: i32,
    pub minor_version: i32,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SiVerInfo {
    pub major: i32,
    pub minor: i32,
    pub build: i32,
    pub version: [u8; 128],
    pub date: [u8; 128],
}

#[derive(Default, Debug, Clone, Copy)]
struct PendingQueue {
    sum_m_data: [i64; 6],
    sum_dt_ms: f64,
    sample_count: u32,
    zero_pending: bool,
    posted: bool,
}

struct SessionShared {
    spw_msg_id: u32,
    hwnd: isize,
    stop: AtomicBool,
    pending: Mutex<PendingQueue>,
}

struct Session {
    shared: Arc<SessionShared>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
const FAKE_HANDLE: usize = 1;

fn log_enabled() -> bool {
    std::env::var("WTURVAL_SIAPP_LOG").as_deref() == Ok("1")
}

fn log_msg(msg: &str) {
    if !log_enabled() {
        return;
    }
    let path = std::env::temp_dir().join("wturval-siapp.log");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{msg}");
    }
}

fn configured_port() -> u16 {
    std::env::var("WTURVAL_SIAPP_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p != 0)
        .unwrap_or(DEFAULT_UDP_PORT)
}

fn register_spw_message() -> u32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;
        let name: Vec<u16> = "SpaceWareMessage00\0".encode_utf16().collect();
        let msg = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        if msg != 0 {
            msg
        } else {
            0xC000
        }
    }
    #[cfg(not(windows))]
    {
        FALLBACK_SPW_MSG_ID
    }
}

fn post_spw_message(hwnd: isize, msg_id: u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
        if hwnd != 0 {
            unsafe {
                PostMessageW(hwnd as *mut c_void, msg_id, 0, 0);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, msg_id);
    }
}

fn parse_wtv1_packet(buf: &[u8]) -> Option<[f32; 6]> {
    if buf.len() != 28 || &buf[0..4] != b"WTV1" {
        return None;
    }
    let mut axes = [0.0f32; 6];
    for (i, slot) in axes.iter_mut().enumerate() {
        let off = 4 + i * 4;
        let val = f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        *slot = if val.is_finite() { val } else { 0.0 };
    }
    Some(axes)
}

/// Maps `WTV1` floats `(tx, ty, tz, rx, ry, rz)` into 3DxWare S80 Y-up integer deltas
/// with isotropic 3D vector acceleration (matching `HIDDev.dll` ResponseCurve=1.7) and
/// sub-integer fractional remainder accumulation so slow movements never stall at 0.
/// Values are strictly clamped to `i16` range because `pk.node` aborts on `i16` overflow.
pub fn compute_s80_step(axes: [f64; 6], dt_secs: f64, rem: &mut [f64; 6]) -> [i32; 6] {
    let [tx, ty, tz, rx, ry, rz] = axes.map(|v| if v.is_finite() { v } else { 0.0 });
    let mapped = [tx, -tz, -ty, rx, -rz, -ry];

    let nt = (mapped[0] * mapped[0] + mapped[1] * mapped[1] + mapped[2] * mapped[2]).sqrt();
    let nr = (mapped[3] * mapped[3] + mapped[4] * mapped[4] + mapped[5] * mapped[5]).sqrt();
    let dt_ratio = (dt_secs / 0.008).clamp(0.1, 6.0);

    let gt = if nt > 1e-6 {
        S80_MAX_COUNTS * nt.min(1.0).powf(CURVE_RESIDUAL_EXP) * dt_ratio
    } else {
        0.0
    };
    let gr = if nr > 1e-6 {
        S80_MAX_COUNTS * nr.min(1.0).powf(CURVE_RESIDUAL_EXP) * dt_ratio
    } else {
        0.0
    };

    let mut out = [0i32; 6];
    for i in 0..6 {
        let gain = if i < 3 { gt } else { gr };
        let val = mapped[i] * gain + rem[i];
        if !val.is_finite() {
            rem[i] = 0.0;
            out[i] = 0;
            continue;
        }
        let whole = val.trunc();
        rem[i] = val - whole;
        out[i] = whole.clamp(-32767.0, 32767.0) as i32;
    }
    out
}

/// Maps `WTV1` HID floats `(tx, ty, tz, rx, ry, rz)` to 3DxWare Y-up `m_data` integers
/// for a nominal 8 ms tick (without carry-over remainder).
pub fn map_wtv1_to_mdata(axes: [f32; 6]) -> [i32; 6] {
    let mut rem = [0.0f64; 6];
    compute_s80_step(axes.map(f64::from), 0.008, &mut rem)
}

fn enqueue_motion(shared: &SessionShared, hwnd: isize, step_m_data: [i32; 6], dt_ms: f64) {
    let should_post = {
        let mut q = match shared.pending.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        for i in 0..6 {
            q.sum_m_data[i] = q.sum_m_data[i].saturating_add(step_m_data[i] as i64);
        }
        q.sum_dt_ms += dt_ms.max(1.0);
        q.sample_count = q.sample_count.saturating_add(1);
        q.zero_pending = false;
        let post = !q.posted && hwnd != 0;
        if post {
            q.posted = true;
        }
        post
    };
    if should_post {
        post_spw_message(hwnd, shared.spw_msg_id);
    }
}

fn enqueue_zero(shared: &SessionShared, hwnd: isize) {
    let should_post = {
        let mut q = match shared.pending.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        q.zero_pending = true;
        let post = !q.posted && hwnd != 0;
        if post {
            q.posted = true;
        }
        post
    };
    if should_post {
        post_spw_message(hwnd, shared.spw_msg_id);
    }
}

fn pop_si_event(shared: &SessionShared, hwnd: isize, flags: i32) -> Option<SiSpwEvent> {
    let (ev, repost) = {
        let mut q = match shared.pending.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        q.posted = false;

        if q.sample_count > 0 {
            let mut m_data = [0i32; 6];
            for (i, slot) in m_data.iter_mut().enumerate() {
                *slot = q.sum_m_data[i].clamp(-32767, 32767) as i32;
            }
            // Match s80trans.dll!UdTransFlush (GetTickCount 16 ms floor => no 16/8 doubling).
            let period = if (flags & SI_AVERAGE_EVENTS) != 0 {
                16
            } else {
                (q.sum_dt_ms.round() as u32).clamp(1, 100)
            };

            q.sum_m_data = [0; 6];
            q.sum_dt_ms = 0.0;
            q.sample_count = 0;

            if m_data.iter().all(|&v| v == 0) {
                if q.zero_pending {
                    q.zero_pending = false;
                    (
                        Some(SiSpwEvent {
                            event_type: SI_ZERO_EVENT,
                            spw_data: SiSpwData::default(),
                        }),
                        false,
                    )
                } else {
                    (None, false)
                }
            } else {
                let repost = q.zero_pending && hwnd != 0;
                if repost {
                    q.posted = true;
                }
                (
                    Some(SiSpwEvent {
                        event_type: SI_MOTION_EVENT,
                        spw_data: SiSpwData {
                            b_data: SiButtonData::default(),
                            m_data,
                            period,
                        },
                    }),
                    repost,
                )
            }
        } else if q.zero_pending {
            q.zero_pending = false;
            (
                Some(SiSpwEvent {
                    event_type: SI_ZERO_EVENT,
                    spw_data: SiSpwData::default(),
                }),
                false,
            )
        } else {
            (None, false)
        }
    };

    if repost {
        post_spw_message(hwnd, shared.spw_msg_id);
    }
    ev
}

fn run_udp_worker(shared: Arc<SessionShared>, hwnd: isize, port: u16) {
    let mut sock: Option<UdpSocket> = None;
    let mut last_bind_attempt: Option<Instant> = None;
    let mut buf = [0u8; 64];
    let mut raw_axes = [0.0f64; 6];
    let mut frac_rem = [0.0f64; 6];
    let mut motion_active = false;
    let mut last_packet: Option<Instant> = None;
    let mut last_tick: Option<Instant> = None;

    while !shared.stop.load(Ordering::Acquire) {
        if sock.is_none() {
            let can_try = last_bind_attempt
                .map(|t| t.elapsed() >= REBIND_RETRY_DELAY)
                .unwrap_or(true);
            if can_try {
                last_bind_attempt = Some(Instant::now());
                match UdpSocket::bind(("127.0.0.1", port)) {
                    Ok(s) => {
                        let _ = s.set_read_timeout(Some(SOCKET_READ_TIMEOUT));
                        log_msg(&format!("UDP listening on 127.0.0.1:{port}"));
                        sock = Some(s);
                    }
                    Err(e) => {
                        log_msg(&format!("UDP bind failed on 127.0.0.1:{port}: {e}"));
                    }
                }
            }
            if sock.is_none() {
                thread::sleep(SOCKET_READ_TIMEOUT);
                continue;
            }
        }

        if !motion_active {
            let Some(ref s) = sock else { continue };
            let _ = s.set_nonblocking(false);
            let _ = s.set_read_timeout(Some(SOCKET_READ_TIMEOUT));
            match s.recv(&mut buf) {
                Ok(n) => {
                    if let Some(axes) = parse_wtv1_packet(&buf[..n]) {
                        let axes_f64 = axes.map(f64::from);
                        if axes_f64.iter().any(|&v| v.abs() >= 1e-5) {
                            let now = Instant::now();
                            raw_axes = axes_f64;
                            last_packet = Some(now);
                            motion_active = true;
                            last_tick = Some(now - TICK_INTERVAL);
                        }
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => {
                    log_msg(&format!("UDP recv error: {e}"));
                    sock = None;
                }
            }
            if !motion_active {
                continue;
            }
        } else {
            let Some(ref s) = sock else { continue };
            let _ = s.set_nonblocking(true);
            let mut sock_err = false;
            loop {
                match s.recv(&mut buf) {
                    Ok(n) => {
                        if let Some(axes) = parse_wtv1_packet(&buf[..n]) {
                            raw_axes = axes.map(f64::from);
                            last_packet = Some(Instant::now());
                        }
                    }
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        break;
                    }
                    Err(e) => {
                        log_msg(&format!("UDP recv error: {e}"));
                        sock_err = true;
                        break;
                    }
                }
            }
            if sock_err {
                sock = None;
                raw_axes = [0.0; 6];
                last_packet = None;
            }
        }

        if last_packet.map(|t| t.elapsed() >= ZERO_TIMEOUT).unwrap_or(true) {
            raw_axes = [0.0; 6];
        }

        let now = Instant::now();
        let dt = last_tick
            .map(|t| now.duration_since(t).as_secs_f64().clamp(0.001, 0.05))
            .unwrap_or(0.008);
        last_tick = Some(now);

        if raw_axes.iter().all(|&v| v.abs() < 1e-5) {
            frac_rem = [0.0; 6];
            motion_active = false;
            last_tick = None;
            enqueue_zero(&shared, hwnd);
        } else {
            let step = compute_s80_step(raw_axes, dt, &mut frac_rem);
            if step.iter().any(|&v| v != 0) {
                enqueue_motion(&shared, hwnd, step, dt * 1000.0);
            }
            let sleep_dur = TICK_INTERVAL.saturating_sub(now.elapsed());
            if !sleep_dur.is_zero() {
                thread::sleep(sleep_dur);
            }
        }
    }
    log_msg("UDP worker stopped");
}

fn open_session(hwnd: isize, port: u16) -> *mut c_void {
    let mut guard = match SESSION.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    // Close any prior session before creating a new one.
    drop(guard.take());

    let spw_msg_id = register_spw_message();
    log_msg(&format!(
        "open_session hwnd=0x{hwnd:x} port={port} msg_id=0x{spw_msg_id:x}"
    ));

    let shared = Arc::new(SessionShared {
        spw_msg_id,
        hwnd,
        stop: AtomicBool::new(false),
        pending: Mutex::new(PendingQueue::default()),
    });
    let worker_shared = Arc::clone(&shared);
    let worker = thread::spawn(move || run_udp_worker(worker_shared, hwnd, port));

    *guard = Some(Session {
        shared,
        worker: Some(worker),
    });
    FAKE_HANDLE as *mut c_void
}

fn close_session() {
    let mut guard = match SESSION.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if let Some(session) = guard.take() {
        drop(session);
        log_msg("close_session done");
    }
}

fn copy_cstr(dst: &mut [u8], src: &[u8]) {
    dst.fill(0);
    let n = src.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
}

#[inline]
fn set_err(code: i32) {
    SpwErrorVal.store(code, Ordering::Relaxed);
}

fn lowest_bit_index(mask: u32) -> i32 {
    if mask == 0 {
        SI_NO_BUTTON
    } else {
        mask.trailing_zeros() as i32
    }
}

// --- Core exports ---

#[no_mangle]
pub unsafe extern "C" fn SiInitialize() -> i32 {
    log_msg("SiInitialize");
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiTerminate() {
    log_msg("SiTerminate");
    close_session();
    set_err(SPW_NO_ERROR);
}

#[no_mangle]
pub unsafe extern "C" fn SiGetNumDevices() -> i32 {
    log_msg("SiGetNumDevices -> 1");
    set_err(SPW_NO_ERROR);
    1
}

#[no_mangle]
pub unsafe extern "C" fn SiDeviceIndex(idx: i32) -> i32 {
    set_err(SPW_NO_ERROR);
    idx.max(0)
}

#[no_mangle]
pub unsafe extern "C" fn SiGetDeviceID(_hdl: *mut c_void) -> i32 {
    set_err(SPW_NO_ERROR);
    0
}

#[no_mangle]
pub unsafe extern "C" fn SiOpenWinInit(pData: *mut SiOpenData, hWnd: isize) {
    log_msg(&format!("SiOpenWinInit hwnd=0x{hWnd:x}"));
    if !pData.is_null() {
        pData.write_unaligned(SiOpenData {
            hwnd: hWnd,
            trans_ctl: 0,
        });
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiOpenWinInitEx(pData: *mut SiOpenDataEx, hWnd: isize) {
    log_msg(&format!("SiOpenWinInitEx hwnd=0x{hWnd:x}"));
    if !pData.is_null() {
        let init = SiOpenDataEx {
            hwnd: hWnd,
            ..Default::default()
        };
        pData.write_unaligned(init);
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiOpen(
    _pAppName: *const c_char,
    _devID: i32,
    _pTypeMask: *const c_void,
    _mode: i32,
    pData: *const SiOpenData,
) -> *mut c_void {
    let hwnd = if pData.is_null() {
        0
    } else {
        pData.read_unaligned().hwnd
    };
    set_err(SPW_NO_ERROR);
    open_session(hwnd, configured_port())
}

#[no_mangle]
pub unsafe extern "C" fn SiOpenEx(
    _pAppName: *const u16,
    _devID: i32,
    _pTypeMask: *const c_void,
    _mode: i32,
    pData: *const SiOpenDataEx,
) -> *mut c_void {
    let hwnd = if pData.is_null() {
        0
    } else {
        pData.read_unaligned().hwnd
    };
    set_err(SPW_NO_ERROR);
    open_session(hwnd, configured_port())
}

#[no_mangle]
pub unsafe extern "C" fn SiOpenPort(
    pAppName: *const c_char,
    _pDevPort: *const c_void,
    mode: i32,
    pData: *const SiOpenData,
) -> *mut c_void {
    SiOpen(pAppName, 0, std::ptr::null(), mode, pData)
}

#[no_mangle]
pub unsafe extern "C" fn SiOpenPortEx(
    pAppName: *const u16,
    _pDevPort: *const c_void,
    mode: i32,
    pData: *const SiOpenDataEx,
) -> *mut c_void {
    SiOpenEx(pAppName, 0, std::ptr::null(), mode, pData)
}

#[no_mangle]
pub unsafe extern "C" fn SiClose(_hdl: *mut c_void) -> i32 {
    log_msg("SiClose");
    close_session();
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiGetEventWinInit(
    pData: *mut SiGetEventData,
    msg: u32,
    wParam: usize,
    lParam: isize,
) {
    if !pData.is_null() {
        pData.write_unaligned(SiGetEventData {
            msg,
            w_param: wParam,
            l_param: lParam,
        });
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiIsSpaceWareEvent(
    pData: *const SiGetEventData,
    pHdl: *mut *mut c_void,
) -> i32 {
    if pData.is_null() {
        return 0;
    }
    let msg = pData.read_unaligned().msg;
    let is_spw = SESSION
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.shared.spw_msg_id == msg))
        .unwrap_or(false);
    if is_spw {
        if !pHdl.is_null() {
            pHdl.write_unaligned(FAKE_HANDLE as *mut c_void);
        }
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiGetEvent(
    _hdl: *mut c_void,
    flags: i32,
    pData: *const SiGetEventData,
    pEvent: *mut SiSpwEvent,
) -> i32 {
    if pData.is_null() || pEvent.is_null() {
        set_err(SI_BAD_VALUE);
        return SI_BAD_VALUE;
    }
    let msg = pData.read_unaligned().msg;

    let shared = {
        let guard = match SESSION.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        let Some(ref session) = *guard else {
            set_err(SI_NOT_EVENT);
            return SI_NOT_EVENT;
        };
        if msg != session.shared.spw_msg_id {
            set_err(SI_NOT_EVENT);
            return SI_NOT_EVENT;
        }
        Arc::clone(&session.shared)
    };

    match pop_si_event(&shared, shared.hwnd, flags) {
        Some(ev) => {
            pEvent.write_unaligned(ev);
            set_err(SI_IS_EVENT);
            SI_IS_EVENT
        }
        None => {
            set_err(SI_SKIP_EVENT);
            SI_SKIP_EVENT
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiPeekEvent(
    _hdl: *mut c_void,
    _flags: i32,
    _pData: *const SiGetEventData,
    _pEvent: *mut SiSpwEvent,
) -> i32 {
    set_err(SI_NOT_EVENT);
    SI_NOT_EVENT
}

#[no_mangle]
pub unsafe extern "C" fn SiDispatch(
    _hdl: *mut c_void,
    _pData: *const SiGetEventData,
    _pEvent: *const SiSpwEvent,
    _pMap: *const c_void,
) -> i32 {
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiButtonPressed(pEvent: *const SiSpwEvent) -> i32 {
    if pEvent.is_null() {
        set_err(SPW_ERROR);
        return SI_NO_BUTTON;
    }
    let ev = pEvent.read_unaligned();
    if ev.event_type == SI_BUTTON_EVENT || ev.event_type == SI_COMBO_EVENT {
        set_err(SPW_NO_ERROR);
        lowest_bit_index(ev.spw_data.b_data.pressed)
    } else {
        set_err(SPW_ERROR);
        SI_NO_BUTTON
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiButtonReleased(pEvent: *const SiSpwEvent) -> i32 {
    if pEvent.is_null() {
        set_err(SPW_ERROR);
        return SI_NO_BUTTON;
    }
    let ev = pEvent.read_unaligned();
    if ev.event_type == SI_BUTTON_EVENT || ev.event_type == SI_COMBO_EVENT {
        set_err(SPW_NO_ERROR);
        lowest_bit_index(ev.spw_data.b_data.released)
    } else {
        set_err(SPW_ERROR);
        SI_NO_BUTTON
    }
}

#[no_mangle]
pub unsafe extern "C" fn SiGetDeviceInfo(_hdl: *mut c_void, pInfo: *mut SiDevInfo) -> i32 {
    log_msg("SiGetDeviceInfo");
    if pInfo.is_null() {
        set_err(SI_BAD_VALUE);
        return SI_BAD_VALUE;
    }
    let mut info = SiDevInfo {
        firmware: [0; 128],
        dev_type: 0xC633,
        num_buttons: 31,
        num_degrees: 6,
        can_beep: 0,
        major_version: 1,
        minor_version: 0,
    };
    copy_cstr(&mut info.firmware, b"WturVal 0.1.0");
    pInfo.write_unaligned(info);
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiGetDeviceName(_hdl: *mut c_void, pName: *mut u8) -> i32 {
    if !pName.is_null() {
        let name = b"SpaceMouse Enterprise\0";
        std::ptr::copy_nonoverlapping(name.as_ptr(), pName, name.len());
    }
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiGetDevicePort(_devID: i32, _pPort: *mut c_void) -> i32 {
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

fn fill_ver_info() -> SiVerInfo {
    let mut info = SiVerInfo {
        major: 1,
        minor: 0,
        build: 0,
        version: [0; 128],
        date: [0; 128],
    };
    copy_cstr(&mut info.version, b"WturVal 0.1.0");
    copy_cstr(&mut info.date, b"2026");
    info
}

#[no_mangle]
pub unsafe extern "C" fn SiGetDriverInfo(pInfo: *mut SiVerInfo) -> i32 {
    if !pInfo.is_null() {
        pInfo.write_unaligned(fill_ver_info());
    }
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn SiGetLibraryInfo(pInfo: *mut SiVerInfo) -> i32 {
    if !pInfo.is_null() {
        pInfo.write_unaligned(fill_ver_info());
    }
    set_err(SPW_NO_ERROR);
    SPW_NO_ERROR
}

#[no_mangle]
pub extern "C" fn SpwErrorString(val: i32) -> *const c_char {
    let s: &'static [u8] = match val {
        SPW_NO_ERROR => b"No error\0",
        SPW_ERROR => b"Error -- function failed\0",
        SI_BAD_HANDLE => b"Invalid handle\0",
        SI_BAD_ID => b"Invalid device ID\0",
        SI_BAD_VALUE => b"Invalid argument value\0",
        SI_IS_EVENT => b"Event is a 3DxWinCore event\0",
        SI_SKIP_EVENT => b"Event is a 3DxWinCore event but it should be skipped\0",
        SI_NOT_EVENT => b"Event is not a 3DxWinCore event\0",
        _ => b"Unknown error\0",
    };
    s.as_ptr() as *const c_char
}

// --- Safe SPW_NO_ERROR stubs for remaining exports referenced by pk.node ---

macro_rules! stub_ret0 {
    ($($name:ident),* $(,)?) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() -> i32 {
                set_err(SPW_NO_ERROR);
                SPW_NO_ERROR
            }
        )*
    };
}

stub_ret0!(
    SiGrabDevice,
    SiReleaseDevice,
    SiRezero,
    SiSetUiMode,
    SiSetLEDs,
    SiBeep,
    SiGrabAttach_ProcessID,
    SiMessageBox,
    SiGetConnectionID,
    SiGetButtonName,
    SiGetButtonNameV3DK,
    SiGetButtonV3DK,
    SiGetCompanyIcon,
    SiGetCompanyLogoFileName,
    SiGetDeviceImageFileName,
    SiOpenWinAddHintBool,
    SiOpenWinAddHintBoolEnum,
    SiOpenWinAddHintFloat,
    SiOpenWinAddHintFloatEnum,
    SiOpenWinAddHintInt,
    SiOpenWinAddHintIntEnum,
    SiOpenWinAddHintString,
    SiOpenWinAddHintStringEnum,
    SiAppCfgAddValueChangedHandler,
    SiAppCfgGetValue,
    SiAppCfgRemoveValueChangedHandler,
    SiAppCfgSetValue,
    SiAppCmdActivateActionSet,
    SiAppCmdWriteActionImages,
    SiAppCmdWriteActionSet,
    SiAppCmdWriteActions,
    SiSyncCreateButtonBank,
    SiSyncDeleteButtonBank,
    SiSyncGetAxesState,
    SiSyncGetAxisLabel,
    SiSyncGetButtonAssignment,
    SiSyncGetCurrentButtonBank,
    SiSyncGetFilter,
    SiSyncGetFunction,
    SiSyncGetNumberOfFunctions,
    SiSyncGetOrientation,
    SiSyncGetScaleOverall,
    SiSyncGetScaleRx,
    SiSyncGetScaleRy,
    SiSyncGetScaleRz,
    SiSyncGetScaleTx,
    SiSyncGetScaleTy,
    SiSyncGetScaleTz,
    SiSyncGetVersion,
    SiSyncInvokeAbsoluteFunction,
    SiSyncInvokeActionID,
    SiSyncInvokeActionIDArg,
    SiSyncNextButtonBank,
    SiSyncPreviousButtonBank,
    SiSyncResumeFileWriting,
    SiSyncSendQuery,
    SiSyncSetAxesState,
    SiSyncSetAxisLabel,
    SiSyncSetButtonAssignment,
    SiSyncSetButtonAssignmentAbsolute,
    SiSyncSetButtonAssignmentV3DKey,
    SiSyncSetButtonName,
    SiSyncSetButtonState,
    SiSyncSetCurrentButtonBank,
    SiSyncSetFilter,
    SiSyncSetGrabSyncID,
    SiSyncSetInfoLine,
    SiSyncSetOrientation,
    SiSyncSetScaleOverall,
    SiSyncSetScaleRx,
    SiSyncSetScaleRy,
    SiSyncSetScaleRz,
    SiSyncSetScaleTx,
    SiSyncSetScaleTy,
    SiSyncSetScaleTz,
    SiSyncSetSyncID,
    SiSyncSuspendFileWriting,
    GetFactory,
    RegisterCallback,
    SiAppCleanUp,
    SiGrabFilterResponse,
    SiGrabRemove_GrabType,
    SiGrabSet_GrabType,
    SiMoveImage,
    SiSetImage,
    SiSlideImage,
    SiSyncGetLCDBacklightIntensityOverall,
    SiSyncGetLEDIntensityOverall,
    SiSyncSetCurrentButtonBankGroup,
    SiSyncSetLCDBacklightIntensityOverall,
    SiSyncSetLEDIntensityOverall,
    SiSyncSetTarget,
    UnregisterCallback,
);

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    fn make_wtv1(axes: [f32; 6]) -> [u8; 28] {
        let mut pkt = [0u8; 28];
        pkt[0..4].copy_from_slice(b"WTV1");
        for (i, v) in axes.into_iter().enumerate() {
            let off = 4 + i * 4;
            pkt[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        pkt
    }

    #[test]
    fn test_abi_struct_layouts() {
        assert_eq!(offset_of!(SiGetEventData, msg), 0x00);
        assert_eq!(offset_of!(SiGetEventData, w_param), 0x04);
        assert_eq!(offset_of!(SiGetEventData, l_param), 0x0C);

        assert_eq!(offset_of!(SiSpwEvent, event_type), 0x00);
        assert_eq!(offset_of!(SiSpwEvent, spw_data), 0x04);
        assert_eq!(offset_of!(SiSpwData, b_data), 0x00);
        assert_eq!(offset_of!(SiSpwData, m_data), 0x10);
        assert_eq!(offset_of!(SiSpwData, period), 0x28);
        assert_eq!(size_of::<SiSpwEvent>(), 48);

        assert_eq!(offset_of!(SiDevInfo, firmware), 0x00);
        assert_eq!(offset_of!(SiDevInfo, dev_type), 0x80);
        assert_eq!(offset_of!(SiDevInfo, num_buttons), 0x84);
        assert_eq!(offset_of!(SiDevInfo, num_degrees), 0x88);
        assert_eq!(offset_of!(SiDevInfo, can_beep), 0x8C);
        assert_eq!(offset_of!(SiDevInfo, major_version), 0x90);
        assert_eq!(offset_of!(SiDevInfo, minor_version), 0x94);
        assert_eq!(size_of::<SiDevInfo>(), 152);

        assert_eq!(offset_of!(SiOpenDataEx, hwnd), 0x00);
        assert_eq!(offset_of!(SiOpenDataEx, trans_ctl), 0x08);
        assert_eq!(offset_of!(SiOpenDataEx, process_id), 0x10);
        assert_eq!(offset_of!(SiOpenDataEx, exe_file), 0x14);
        assert_eq!(offset_of!(SiOpenDataEx, lib_flag), 0x21C);
        assert_eq!(offset_of!(SiOpenDataEx, count), 0x224);
        assert_eq!(offset_of!(SiOpenDataEx, p_hints), 0x228);
    }

    #[test]
    fn test_s80_curve_remainder_and_clamping() {
        // Full deflection on tx at 8 ms tick -> 512 counts; SI_AVERAGE_EVENTS preserves 512 at period=16.
        let mut rem = [0.0f64; 6];
        let step = compute_s80_step([1.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0.008, &mut rem);
        assert_eq!(step, [512, 0, 0, 0, 0, 0]);

        let shared = SessionShared {
            spw_msg_id: 0xC123,
            hwnd: 0,
            stop: AtomicBool::new(false),
            pending: Mutex::new(PendingQueue::default()),
        };
        enqueue_motion(&shared, 0, step, 8.0);
        let ev = pop_si_event(&shared, 0, SI_AVERAGE_EVENTS).expect("expected motion event");
        let ev_type = ev.event_type;
        let m_data = ev.spw_data.m_data;
        let period = ev.spw_data.period;
        assert_eq!(ev_type, SI_MOTION_EVENT);
        assert_eq!(period, 16);
        assert_eq!(m_data[0], 512);

        // Verify axis mapping [tx, -tz, -ty, rx, -rz, -ry] and clamping.
        let mapped = map_wtv1_to_mdata([1.0, -0.5, 0.25, 0.5, -1.0, 0.75]);
        assert_eq!(mapped, [512, -128, 256, 256, -384, 512]);

        let clamped = map_wtv1_to_mdata([100.0, -100.0, 100.0, -100.0, f32::NAN, f32::INFINITY]);
        assert_eq!(clamped, [32767, -32767, 32767, -32767, 0, 0]);
        assert!(parse_wtv1_packet(b"BAD!").is_none());

        // Sub-integer micro-deflection (0.001) accumulates and emits non-zero counts over ticks.
        let mut micro_rem = [0.0f64; 6];
        let mut total_emitted = 0i32;
        for _ in 0..20 {
            let s = compute_s80_step([0.001, 0.0, 0.0, 0.0, 0.0, 0.0], 0.008, &mut micro_rem);
            total_emitted += s[0];
        }
        assert!(total_emitted > 0);
    }

    #[test]
    fn test_queue_coalescing_and_trailing_zero() {
        let shared = SessionShared {
            spw_msg_id: 0xC124,
            hwnd: 0,
            stop: AtomicBool::new(false),
            pending: Mutex::new(PendingQueue::default()),
        };

        enqueue_motion(&shared, 0, [100, 0, -50, 0, 0, 0], 8.0);
        enqueue_motion(&shared, 0, [140, 0, -70, 0, 0, 0], 8.0);
        enqueue_zero(&shared, 0);

        let ev1 = pop_si_event(&shared, 0, SI_AVERAGE_EVENTS).expect("expected coalesced motion");
        let t1 = ev1.event_type;
        let m1 = ev1.spw_data.m_data;
        let p1 = ev1.spw_data.period;
        assert_eq!(t1, SI_MOTION_EVENT);
        assert_eq!(p1, 16);
        assert_eq!(m1, [240, 0, -120, 0, 0, 0]);

        let ev2 = pop_si_event(&shared, 0, SI_AVERAGE_EVENTS).expect("expected trailing zero");
        let t2 = ev2.event_type;
        assert_eq!(t2, SI_ZERO_EVENT);
        assert!(pop_si_event(&shared, 0, SI_AVERAGE_EVENTS).is_none());
    }

    #[test]
    fn test_udp_session_roundtrip() {
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        unsafe {
            assert_eq!(SiInitialize(), SPW_NO_ERROR);
            let mut open_ex = SiOpenDataEx::default();
            SiOpenWinInitEx(&mut open_ex, 0);
            let hdl = open_session(0, port);
            assert!(!hdl.is_null());

            let msg_id = SESSION.lock().unwrap().as_ref().unwrap().shared.spw_msg_id;
            let sender = UdpSocket::bind("127.0.0.1:0").unwrap();

            // Wait briefly for worker socket bind
            thread::sleep(Duration::from_millis(60));

            // Wrong window message returns SI_NOT_EVENT
            let mut bad_ed = SiGetEventData::default();
            SiGetEventWinInit(&mut bad_ed, msg_id + 1, 0, 0);
            let mut ev = SiSpwEvent::default();
            assert_eq!(SiGetEvent(hdl, SI_AVERAGE_EVENTS, &bad_ed, &mut ev), SI_NOT_EVENT);

            // Motion packet (direct 125 Hz output without LPF smoothing)
            let pkt = make_wtv1([1.0, -1.0, 0.0, 0.0, 0.0, 0.5]);
            sender.send_to(&pkt, ("127.0.0.1", port)).unwrap();
            let mut good_ed = SiGetEventData::default();
            SiGetEventWinInit(&mut good_ed, msg_id, 0, 0);

            let mut got = SI_SKIP_EVENT;
            for _ in 0..100 {
                got = SiGetEvent(hdl, SI_AVERAGE_EVENTS, &good_ed, &mut ev);
                if got == SI_IS_EVENT {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(got, SI_IS_EVENT);
            let ev_type = ev.event_type;
            let m_data = ev.spw_data.m_data;
            let period = ev.spw_data.period;
            assert_eq!(ev_type, SI_MOTION_EVENT);
            assert_eq!(period, 16);
            assert!(
                m_data[0] > 200 && m_data[0] <= 2048,
                "unexpected m_data[0]={}",
                m_data[0]
            );
            assert_eq!(m_data[1], 0);
            assert!(
                m_data[2] > 200 && m_data[2] <= 2048,
                "unexpected m_data[2]={}",
                m_data[2]
            );
            assert_eq!(m_data[3], 0);
            assert!(
                m_data[4] < -100 && m_data[4] >= -1024,
                "unexpected m_data[4]={}",
                m_data[4]
            );
            assert_eq!(m_data[5], 0);

            // Zero packet emits SI_ZERO_EVENT immediately on next tick
            let zpkt = make_wtv1([0.0; 6]);
            sender.send_to(&zpkt, ("127.0.0.1", port)).unwrap();
            let mut saw_zero = false;
            for _ in 0..40 {
                let rc = SiGetEvent(hdl, SI_AVERAGE_EVENTS, &good_ed, &mut ev);
                if rc == SI_IS_EVENT && ev.event_type == SI_ZERO_EVENT {
                    saw_zero = true;
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(saw_zero);

            assert_eq!(SiClose(hdl), SPW_NO_ERROR);
            SiTerminate();
        }
    }
}
