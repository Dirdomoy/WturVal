#![allow(
    non_snake_case,
    non_camel_case_types,
    non_upper_case_globals,
    clippy::missing_safety_doc
)]

use std::cell::RefCell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::OpenOptions;
use std::io::Write;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const NL_NO_ERROR: i32 = 0;
pub const NL_ERROR_PARAM: i32 = -1;

pub const NL_TYPE_BOOL: i32 = 1;
pub const NL_TYPE_INT32: i32 = 2;
pub const NL_TYPE_FLOAT: i32 = 3;
pub const NL_TYPE_DOUBLE: i32 = 4;
pub const NL_TYPE_POINT3D: i32 = 5;
pub const NL_TYPE_VECTOR3D: i32 = 6;
pub const NL_TYPE_MATRIX: i32 = 7;
pub const NL_TYPE_BOX: i32 = 11;

const DEFAULT_UDP_PORT: u16 = 38416;
const ZERO_TIMEOUT: Duration = Duration::from_millis(150);
const SOCKET_READ_TIMEOUT: Duration = Duration::from_millis(50);
const REBIND_RETRY_DELAY: Duration = Duration::from_millis(500);
const RAYCAST_INTERVAL: Duration = Duration::from_millis(25);
const RETICLE_RINGS: [f64; 3] = [0.03, 0.065, 0.11];
const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
const RETICLE_DIRS_8: [(f64, f64); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (D, D),
    (-D, D),
    (D, -D),
    (-D, -D),
];
const INPUT_SMOOTH_TAU: f64 = 0.005;
const STOP_SMOOTH_TAU: f64 = 0.0025;

#[cfg(windows)]
const WM_NAV_WAKE: u32 = 0x8000 + 0x57; // WM_APP + 0x57
#[cfg(windows)]
const TIMER_ID: usize = 1;

pub type NlGetFn =
    unsafe extern "C" fn(param: usize, name: *const c_char, value: *mut NlValue) -> i32;
pub type NlSetFn =
    unsafe extern "C" fn(param: usize, name: *const c_char, value: *const NlValue) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NlAccessor {
    pub name: *const c_char,
    pub fn_get: Option<NlGetFn>,
    pub fn_set: Option<NlSetFn>,
    pub param: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NlValue {
    pub val_type: i32,
    pub _pad: i32,
    pub data: [f64; 16],
}

impl Default for NlValue {
    fn default() -> Self {
        Self {
            val_type: 0,
            _pad: 0,
            data: [0.0; 16],
        }
    }
}

impl NlValue {
    pub fn from_bool(v: bool) -> Self {
        let mut out = Self {
            val_type: NL_TYPE_BOOL,
            ..Default::default()
        };
        unsafe {
            (out.data.as_mut_ptr() as *mut i32).write_unaligned(i32::from(v));
        }
        out
    }

    pub fn from_i32(v: i32) -> Self {
        let mut out = Self {
            val_type: NL_TYPE_INT32,
            ..Default::default()
        };
        unsafe {
            (out.data.as_mut_ptr() as *mut i32).write_unaligned(v);
        }
        out
    }

    pub fn from_point3(p: [f64; 3]) -> Self {
        let mut out = Self {
            val_type: NL_TYPE_POINT3D,
            ..Default::default()
        };
        out.data[..3].copy_from_slice(&p);
        out
    }

    pub fn from_vector3(v: [f64; 3]) -> Self {
        let mut out = Self {
            val_type: NL_TYPE_VECTOR3D,
            ..Default::default()
        };
        out.data[..3].copy_from_slice(&v);
        out
    }

    pub fn from_box(b: [f64; 6]) -> Self {
        let mut out = Self {
            val_type: NL_TYPE_BOX,
            ..Default::default()
        };
        out.data[..6].copy_from_slice(&b);
        out
    }

    pub fn from_matrix(m: [f64; 16]) -> Self {
        Self {
            val_type: NL_TYPE_MATRIX,
            _pad: 0,
            data: m,
        }
    }

    pub fn as_bool(&self) -> bool {
        unsafe { (self.data.as_ptr() as *const i32).read_unaligned() != 0 }
    }

    pub fn as_f64(&self) -> Option<f64> {
        let v = match self.val_type {
            NL_TYPE_FLOAT => unsafe { (self.data.as_ptr() as *const f32).read_unaligned() as f64 },
            NL_TYPE_DOUBLE => self.data[0],
            _ => return None,
        };
        v.is_finite().then_some(v)
    }

    pub fn as_point3(&self) -> Option<[f64; 3]> {
        let p = [self.data[0], self.data[1], self.data[2]];
        p.iter().all(|v| v.is_finite()).then_some(p)
    }

    pub fn as_box(&self) -> Option<[f64; 6]> {
        let b = [
            self.data[0],
            self.data[1],
            self.data[2],
            self.data[3],
            self.data[4],
            self.data[5],
        ];
        b.iter().all(|v| v.is_finite()).then_some(b)
    }

    pub fn as_matrix(&self) -> Option<[f64; 16]> {
        self.data.iter().all(|v| v.is_finite()).then_some(self.data)
    }
}

// --- Tiny 3D math helpers (zero external deps) ---

type Vec3 = [f64; 3];

#[inline]
fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
fn normalize(a: Vec3) -> Vec3 {
    let l = len(a);
    if l < 1e-12 {
        [0.0, 0.0, 0.0]
    } else {
        scale(a, 1.0 / l)
    }
}

#[inline]
fn lerp(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    add(a, scale(sub(b, a), t))
}

/// Rodrigues' rotation of vector `v` around axis `omega` by angle `|omega|`.
fn rotate_vec(v: Vec3, omega: Vec3) -> Vec3 {
    let angle = len(omega);
    if angle < 1e-12 {
        return v;
    }
    let k = scale(omega, 1.0 / angle);
    let (s, c) = angle.sin_cos();
    let kv = cross(k, v);
    let kdotv = dot(k, v);
    add(
        add(scale(v, c), scale(kv, s)),
        scale(k, kdotv * (1.0 - c)),
    )
}

#[derive(Clone, Copy, Debug)]
struct CameraStepOut {
    matrix: [f64; 16],
    pivot: Vec3,
    zoom_factor: f64,
}

fn step_camera_math(
    m: [f64; 16],
    pivot: Vec3,
    axes: [f64; 6],
    dt: f64,
    is_persp: bool,
    lock_horizon: bool,
) -> CameraStepOut {
    let [tx, ty, tz, rx, ry, rz] = axes;
    let right0 = normalize([m[0], m[1], m[2]]);
    let up0 = normalize([m[4], m[5], m[6]]);
    let back0 = normalize([m[8], m[9], m[10]]);
    let eye0 = [m[12], m[13], m[14]];

    let rot_scale = 4.5 * dt;
    let yaw_axis = if lock_horizon { [0.0, 1.0, 0.0] } else { up0 };
    let wx = -rx * rot_scale;
    let wy = rz * rot_scale;
    let wz = if lock_horizon { 0.0 } else { -ry * rot_scale };
    let omega = add(
        add(scale(right0, wx), scale(yaw_axis, wy)),
        scale(back0, wz),
    );

    let back = normalize(rotate_vec(back0, omega));
    let up_rot = rotate_vec(up0, omega);
    let mut right = normalize(cross(up_rot, back));
    if len(right) < 1e-6 {
        right = normalize(rotate_vec(right0, omega));
    }
    if lock_horizon && back[1].abs() < 0.999 {
        let target_right = normalize(cross([0.0, 1.0, 0.0], back));
        if len(target_right) > 1e-6 {
            let align = 1.0 - (-18.0 * dt).exp();
            let blended = lerp(right, target_right, align);
            if len(blended) > 1e-6 {
                right = normalize(blended);
            }
        }
    }
    let up = normalize(cross(back, right));

    let rel_rot = rotate_vec(sub(eye0, pivot), omega);
    let ref_dist = len(sub(eye0, pivot)).clamp(0.05, 10000.0);
    let pan_mag = (tx * tx + tz * tz).sqrt().min(1.0);
    let pan_boost = 1.0 + pan_mag * pan_mag;
    let pan_delta = scale(
        add(scale(right0, -tx), scale(up0, tz)),
        ref_dist * 1.6 * pan_boost * dt,
    );
    let zoom_factor = (-ty * 3.5 * dt).exp();

    let new_pivot = add(pivot, pan_delta);
    let new_eye = if is_persp {
        let dolly = ref_dist * (zoom_factor - 1.0);
        add(add(add(pivot, rel_rot), pan_delta), scale(back, dolly))
    } else {
        add(add(pivot, rel_rot), pan_delta)
    };

    let matrix = [
        right[0], right[1], right[2], 0.0,
        up[0], up[1], up[2], 0.0,
        back[0], back[1], back[2], 0.0,
        new_eye[0], new_eye[1], new_eye[2], 1.0,
    ];
    CameraStepOut {
        matrix,
        pivot: new_pivot,
        zoom_factor,
    }
}

// --- Session & IPC state ---

struct OwnedAccessor {
    name: String,
    c_name: CString,
    fn_get: Option<NlGetFn>,
    fn_set: Option<NlSetFn>,
    param: usize,
}

#[derive(Default)]
struct UdpInput {
    axes: [f64; 6],
    last_packet: Option<Instant>,
}

struct SharedWorker {
    stop: AtomicBool,
    wake_posted: AtomicBool,
    input: Mutex<UdpInput>,
}

struct ViewBasis {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

fn pivot_view_offset(
    view: &ViewBasis,
    pivot: Vec3,
    is_persp: bool,
    tan_half_fov: f64,
    ortho_span: f64,
) -> (bool, f64) {
    let to_p = sub(pivot, view.eye);
    let z = dot(to_p, view.forward);
    if is_persp {
        if z <= 0.02 {
            return (true, 1.0);
        }
        let denom = (z * tan_half_fov.max(0.15) * 2.0).max(1e-6);
        let nx = dot(to_p, view.right) / denom;
        let ny = dot(to_p, view.up) / denom;
        (false, (nx * nx + ny * ny).sqrt())
    } else {
        let span = ortho_span.max(0.1);
        let nx = dot(to_p, view.right) / span;
        let ny = dot(to_p, view.up) / span;
        (false, (nx * nx + ny * ny).sqrt())
    }
}

struct MainState {
    accessors: Vec<OwnedAccessor>,
    shared: Arc<SharedWorker>,
    worker: Option<JoinHandle<()>>,
    hwnd: isize,
    smoothed_axes: [f64; 6],
    nav_active: bool,
    pivot: Vec3,
    has_pivot: bool,
    cached_ray_hit: Option<Vec3>,
    last_tick: Option<Instant>,
    last_raycast: Option<Instant>,
}

impl MainState {
    fn find(&self, name: &str) -> Option<&OwnedAccessor> {
        self.accessors.iter().find(|a| a.name == name)
    }

    fn get_prop(&self, name: &str) -> Option<NlValue> {
        let acc = self.find(name)?;
        let f = acc.fn_get?;
        let mut val = NlValue::default();
        let rc = unsafe { f(acc.param, acc.c_name.as_ptr(), &mut val) };
        (rc == 0).then_some(val)
    }

    fn set_prop(&self, name: &str, val: NlValue) -> bool {
        let Some(acc) = self.find(name) else {
            return false;
        };
        let Some(f) = acc.fn_set else {
            return false;
        };
        let rc = unsafe { f(acc.param, acc.c_name.as_ptr(), &val) };
        rc == 0
    }

    fn cast_ray(&self, orig: Vec3, dir: Vec3) -> Option<Vec3> {
        self.set_prop("hit.lookfrom", NlValue::from_point3(orig));
        self.set_prop("hit.direction", NlValue::from_vector3(dir));
        let hit = self.get_prop("hit.lookat")?;
        (hit.val_type == NL_TYPE_POINT3D).then_some(hit.as_point3())?
    }

    fn raycast_reticle(
        &self,
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        forward: Vec3,
        is_persp: bool,
        ortho_span: f64,
    ) -> Option<Vec3> {
        if let Some(hit) = self.cast_ray(eye, forward) {
            return Some(hit);
        }

        // Center-priority reticle rings: innermost ring with a hit wins; closest depth breaks ties.
        for s in RETICLE_RINGS {
            let mut best_hit: Option<Vec3> = None;
            let mut best_depth = f64::INFINITY;
            for (dx, dy) in RETICLE_DIRS_8 {
                let (orig, dir) = if is_persp {
                    let d = normalize(add(
                        forward,
                        add(scale(right, dx * s), scale(up, dy * s)),
                    ));
                    (eye, d)
                } else {
                    let offset = scale(add(scale(right, dx), scale(up, dy)), s * ortho_span);
                    (add(eye, offset), forward)
                };
                if let Some(hit) = self.cast_ray(orig, dir) {
                    let depth = dot(sub(hit, orig), forward);
                    if (!is_persp || depth > 0.0) && depth < best_depth {
                        best_depth = depth;
                        best_hit = Some(hit);
                    }
                }
            }
            if best_hit.is_some() {
                return best_hit;
            }
        }
        None
    }

    fn acquire_initial_pivot(
        &mut self,
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        forward: Vec3,
        is_persp: bool,
        ortho_span: f64,
    ) -> Vec3 {
        let hit = self.raycast_reticle(eye, right, up, forward, is_persp, ortho_span);
        self.cached_ray_hit = hit;
        if let Some(p) = hit {
            return p;
        }
        if let Some(p) = self.get_prop("pivot.position").and_then(|v| v.as_point3()) {
            return p;
        }
        if let Some(b) = self.get_prop("model.extents").and_then(|v| v.as_box()) {
            return [
                (b[0] + b[3]) * 0.5,
                (b[1] + b[4]) * 0.5,
                (b[2] + b[5]) * 0.5,
            ];
        }
        add(eye, scale(forward, 2.0))
    }

    fn tick_main_thread(&mut self, now: Instant) {
        self.shared.wake_posted.store(false, Ordering::Release);
        let raw = self
            .shared
            .input
            .lock()
            .map(|g| g.axes)
            .unwrap_or([0.0; 6]);

        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f64().clamp(0.0005, 0.05))
            .unwrap_or(0.008);
        self.last_tick = Some(now);

        let raw_idle = raw.iter().all(|&v| v.abs() < 1e-5);
        let tau = if raw_idle {
            STOP_SMOOTH_TAU
        } else {
            INPUT_SMOOTH_TAU
        };
        let alpha = 1.0 - (-dt / tau).exp();
        for i in 0..6 {
            let mut v = self.smoothed_axes[i] + (raw[i] - self.smoothed_axes[i]) * alpha;
            if raw_idle && v.abs() < 1e-4 {
                v = 0.0;
            }
            self.smoothed_axes[i] = v;
        }

        if self.smoothed_axes.iter().all(|&v| v.abs() < 1e-5) {
            if self.nav_active {
                self.nav_active = false;
                self.last_tick = None;
                kill_nav_timer(self.hwnd);
                self.set_prop("motion", NlValue::from_bool(false));
            }
            return;
        }

        let Some(m) = self.get_prop("view.affine").and_then(|v| v.as_matrix()) else {
            return;
        };
        let right0 = normalize([m[0], m[1], m[2]]);
        let up0 = normalize([m[4], m[5], m[6]]);
        let back0 = normalize([m[8], m[9], m[10]]);
        let forward0 = scale(back0, -1.0);
        let eye0 = [m[12], m[13], m[14]];

        let is_persp = self
            .get_prop("view.perspective")
            .map(|v| v.as_bool())
            .unwrap_or(true);
        let view_ext = if !is_persp {
            self.get_prop("view.extents").and_then(|v| v.as_box())
        } else {
            None
        };
        let ortho_span = view_ext
            .map(|ext| (ext[3] - ext[0]).abs().max((ext[4] - ext[1]).abs()).max(0.1))
            .unwrap_or(2.0);
        let tan_half_fov = if is_persp {
            self.get_prop("view.fov")
                .and_then(|v| v.as_f64())
                .map(|fov| {
                    let rad = if fov > std::f64::consts::PI {
                        fov.to_radians()
                    } else {
                        fov
                    };
                    (rad * 0.5).tan().clamp(0.15, 2.0)
                })
                .unwrap_or(0.42)
        } else {
            0.42
        };

        if !self.nav_active {
            self.nav_active = true;
            start_nav_timer(self.hwnd);
            self.set_prop("motion", NlValue::from_bool(true));
            let p = self.acquire_initial_pivot(eye0, right0, up0, forward0, is_persp, ortho_span);
            self.pivot = p;
            self.has_pivot = true;
            self.last_raycast = Some(now);
            self.set_prop("pivot.position", NlValue::from_point3(p));
        } else if !self.has_pivot {
            let p = self.acquire_initial_pivot(eye0, right0, up0, forward0, is_persp, ortho_span);
            self.pivot = p;
            self.has_pivot = true;
            self.last_raycast = Some(now);
        } else {
            let tx = self.smoothed_axes[0];
            let ty = self.smoothed_axes[1];
            let tz = self.smoothed_axes[2];
            let rx = self.smoothed_axes[3];
            let ry = self.smoothed_axes[4];
            let rz = self.smoothed_axes[5];
            let trans_mag = (tx * tx + ty * ty + tz * tz).sqrt();
            let rot_mag = (rx * rx + ry * ry + rz * rz).sqrt();
        let view = ViewBasis {
            eye: eye0,
            right: right0,
            up: up0,
            forward: forward0,
        };
        let (behind, r_screen) =
            pivot_view_offset(&view, self.pivot, is_persp, tan_half_fov, ortho_span);
            let need_reacquire =
                behind || r_screen > 0.18 || (trans_mag >= 0.035 && trans_mag >= rot_mag * 0.85);
            let ray_due = self
                .last_raycast
                .map(|t| now.duration_since(t) >= RAYCAST_INTERVAL)
                .unwrap_or(true);
            if need_reacquire {
                if behind || ray_due {
                    self.last_raycast = Some(now);
                    self.cached_ray_hit =
                        self.raycast_reticle(eye0, right0, up0, forward0, is_persp, ortho_span);
                }
                if let Some(hit) = self.cached_ray_hit {
                    if behind {
                        self.pivot = hit;
                    } else {
                        let off_factor = ((r_screen - 0.12) * 3.5).clamp(0.0, 1.0);
                        let rate = 12.0 + 18.0 * off_factor;
                        self.pivot = lerp(self.pivot, hit, 1.0 - (-rate * dt).exp());
                    }
                } else if behind || r_screen > 0.30 {
                    let prev_d = len(sub(eye0, self.pivot)).clamp(0.1, 10000.0);
                    let sky_anchor = add(eye0, scale(forward0, prev_d));
                    self.pivot = if behind {
                        sky_anchor
                    } else {
                        lerp(self.pivot, sky_anchor, 1.0 - (-8.0 * dt).exp())
                    };
                }
            }
        }

        let lock_horizon = LOCK_HORIZON.load(Ordering::Acquire);
        let out = step_camera_math(
            m,
            self.pivot,
            self.smoothed_axes,
            dt,
            is_persp,
            lock_horizon,
        );
        self.pivot = out.pivot;

        self.set_prop("transaction", NlValue::from_i32(1));
        self.set_prop("view.affine", NlValue::from_matrix(out.matrix));
        self.set_prop("pivot.position", NlValue::from_point3(out.pivot));
        if !is_persp && self.smoothed_axes[1].abs() > 1e-5 {
            if let Some(ext) = view_ext {
                let cx = (ext[0] + ext[3]) * 0.5;
                let cy = (ext[1] + ext[4]) * 0.5;
                let hx = ((ext[3] - ext[0]) * 0.5 * out.zoom_factor).max(1e-4);
                let hy = ((ext[4] - ext[1]) * 0.5 * out.zoom_factor).max(1e-4);
                self.set_prop(
                    "view.extents",
                    NlValue::from_box([cx - hx, cy - hy, ext[2], cx + hx, cy + hy, ext[5]]),
                );
            }
        }
        self.set_prop("transaction", NlValue::from_i32(0));
    }

    fn shutdown(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        if self.nav_active {
            self.nav_active = false;
            self.set_prop("motion", NlValue::from_bool(false));
        }
        destroy_nav_window(self.hwnd);
        self.hwnd = 0;
    }
}

static LOCK_HORIZON: AtomicBool = AtomicBool::new(false);

thread_local! {
    static MAIN_STATE: RefCell<Option<MainState>> = const { RefCell::new(None) };
}

fn log_msg(msg: &str) {
    if std::env::var("WTURVAL_NAVLIB_LOG").as_deref() != Ok("1") {
        return;
    }
    let path = std::env::temp_dir().join("wturval-navlib.log");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{msg}");
    }
}

fn configured_port() -> u16 {
    std::env::var("WTURVAL_NAVLIB_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p != 0)
        .unwrap_or(DEFAULT_UDP_PORT)
}

fn parse_wtv1_packet(buf: &[u8]) -> Option<[f64; 6]> {
    if buf.len() != 28 || &buf[0..4] != b"WTV1" {
        return None;
    }
    let mut axes = [0.0f64; 6];
    for (i, slot) in axes.iter_mut().enumerate() {
        let off = 4 + i * 4;
        let val = f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) as f64;
        *slot = if val.is_finite() { val } else { 0.0 };
    }
    Some(axes)
}

#[cfg(windows)]
fn post_wake(hwnd: isize, shared: &SharedWorker) {
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
    if hwnd != 0 && !shared.wake_posted.swap(true, Ordering::AcqRel) {
        unsafe {
            PostMessageW(hwnd as *mut c_void, WM_NAV_WAKE, 0, 0);
        }
    }
}

#[cfg(not(windows))]
fn post_wake(_hwnd: isize, _shared: &SharedWorker) {}

#[cfg(windows)]
fn start_nav_timer(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetTimer;
    if hwnd != 0 {
        unsafe {
            SetTimer(hwnd as *mut c_void, TIMER_ID, 8, None);
        }
    }
}

#[cfg(not(windows))]
fn start_nav_timer(_hwnd: isize) {}

#[cfg(windows)]
fn kill_nav_timer(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::KillTimer;
    if hwnd != 0 {
        unsafe {
            KillTimer(hwnd as *mut c_void, TIMER_ID);
        }
    }
}

#[cfg(not(windows))]
fn kill_nav_timer(_hwnd: isize) {}

#[cfg(windows)]
unsafe extern "system" fn nav_wndproc(
    hwnd: *mut c_void,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_TIMER};
    if msg == WM_NAV_WAKE || (msg == WM_TIMER && wparam == TIMER_ID) {
        MAIN_STATE.with(|cell| {
            if let Ok(mut opt) = cell.try_borrow_mut() {
                if let Some(state) = opt.as_mut() {
                    state.tick_main_thread(Instant::now());
                }
            }
        });
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
fn create_nav_window() -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, SetWindowLongPtrW, GWLP_WNDPROC, HWND_MESSAGE,
    };
    let cls: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "WturValNavLib\0".encode_utf16().collect();
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return 0;
        }
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, nav_wndproc as *const () as usize as isize);
        hwnd as isize
    }
}

#[cfg(not(windows))]
fn create_nav_window() -> isize {
    0
}

#[cfg(windows)]
fn destroy_nav_window(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, KillTimer};
    if hwnd != 0 {
        unsafe {
            KillTimer(hwnd as *mut c_void, TIMER_ID);
            DestroyWindow(hwnd as *mut c_void);
        }
    }
}

#[cfg(not(windows))]
fn destroy_nav_window(_hwnd: isize) {}

fn run_udp_worker(shared: Arc<SharedWorker>, hwnd: isize, port: u16) {
    let mut sock: Option<UdpSocket> = None;
    let mut last_bind_attempt: Option<Instant> = None;
    let mut buf = [0u8; 64];
    let mut raw_active = false;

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

        let Some(ref s) = sock else { continue };
        match s.recv(&mut buf) {
            Ok(n) => {
                if let Some(axes) = parse_wtv1_packet(&buf[..n]) {
                    let is_zero = axes.iter().all(|&v| v.abs() < 1e-5);
                    if let Ok(mut inp) = shared.input.lock() {
                        inp.axes = axes;
                        inp.last_packet = Some(Instant::now());
                    }
                    if !is_zero || raw_active {
                        raw_active = !is_zero;
                        post_wake(hwnd, &shared);
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if raw_active {
                    let timed_out = shared
                        .input
                        .lock()
                        .ok()
                        .and_then(|g| g.last_packet)
                        .map(|t| t.elapsed() >= ZERO_TIMEOUT)
                        .unwrap_or(true);
                    if timed_out {
                        raw_active = false;
                        if let Ok(mut inp) = shared.input.lock() {
                            inp.axes = [0.0; 6];
                        }
                        post_wake(hwnd, &shared);
                    }
                }
            }
            Err(e) => {
                log_msg(&format!("UDP recv error: {e}"));
                sock = None;
            }
        }
    }
    log_msg("UDP worker stopped");
}

// --- Official 5 TDxNavLib.dll exports ---

#[no_mangle]
pub unsafe extern "C" fn NlCreate(
    pnh: *mut usize,
    appname: *const c_char,
    accessors: *const NlAccessor,
    accessor_count: usize,
    _options: *const c_void,
) -> i32 {
    if pnh.is_null() {
        return NL_ERROR_PARAM;
    }
    let app = if !appname.is_null() {
        CStr::from_ptr(appname).to_string_lossy().into_owned()
    } else {
        String::new()
    };
    log_msg(&format!("NlCreate app='{app}' accessors={accessor_count}"));

    // Tear down any prior session on this thread.
    MAIN_STATE.with(|cell| {
        if let Some(mut old) = cell.borrow_mut().take() {
            old.shutdown();
        }
    });

    LOCK_HORIZON.store(false, Ordering::Release);

    let mut owned = Vec::new();
    if !accessors.is_null() {
        let count = accessor_count.min(4096);
        owned.reserve(count.min(256));
        for i in 0..count {
            let acc = *accessors.add(i);
            if acc.name.is_null() {
                continue;
            }
            let cstr = CStr::from_ptr(acc.name);
            let name = cstr.to_string_lossy().into_owned();
            if let Ok(c_name) = CString::new(name.as_str()) {
                owned.push(OwnedAccessor {
                    name,
                    c_name,
                    fn_get: acc.fn_get,
                    fn_set: acc.fn_set,
                    param: acc.param,
                });
            }
        }
    }

    let hwnd = create_nav_window();
    let port = configured_port();
    let shared = Arc::new(SharedWorker {
        stop: AtomicBool::new(false),
        wake_posted: AtomicBool::new(false),
        input: Mutex::new(UdpInput::default()),
    });
    let worker_shared = Arc::clone(&shared);
    let worker = thread::spawn(move || run_udp_worker(worker_shared, hwnd, port));

    MAIN_STATE.with(|cell| {
        *cell.borrow_mut() = Some(MainState {
            accessors: owned,
            shared,
            worker: Some(worker),
            hwnd,
            smoothed_axes: [0.0; 6],
            nav_active: false,
            pivot: [0.0; 3],
            has_pivot: false,
            cached_ray_hit: None,
            last_tick: None,
            last_raycast: None,
        });
    });

    *pnh = 1;
    NL_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn NlClose(_nh: usize) -> i32 {
    log_msg("NlClose");
    MAIN_STATE.with(|cell| {
        if let Some(mut state) = cell.borrow_mut().take() {
            state.shutdown();
        }
    });
    NL_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn NlGetType(_name: *const c_char) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "C" fn NlReadValue(
    _nh: usize,
    name: *const c_char,
    value: *mut NlValue,
) -> i32 {
    if name.is_null() || value.is_null() {
        return NL_ERROR_PARAM;
    }
    let key = CStr::from_ptr(name).to_string_lossy();
    if key == "settings.LockHorizon" {
        let locked = LOCK_HORIZON.load(Ordering::Acquire);
        value.write_unaligned(NlValue::from_bool(locked));
        log_msg(&format!("NlReadValue '{key}' -> {locked}"));
        return NL_NO_ERROR;
    }
    log_msg(&format!("NlReadValue '{key}' -> unhandled"));
    NL_NO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn NlWriteValue(
    _nh: usize,
    name: *const c_char,
    value: *const NlValue,
) -> i32 {
    if name.is_null() || value.is_null() {
        return NL_ERROR_PARAM;
    }
    let key = CStr::from_ptr(name).to_string_lossy();
    let v = value.read_unaligned();
    if key == "settings.LockHorizon" {
        let locked = v.as_bool();
        LOCK_HORIZON.store(locked, Ordering::Release);
        log_msg(&format!("NlWriteValue '{key}' = {locked}"));
        return NL_NO_ERROR;
    }
    if key == "motion" && !v.as_bool() {
        MAIN_STATE.with(|cell| {
            if let Ok(mut opt) = cell.try_borrow_mut() {
                if let Some(state) = opt.as_mut() {
                    state.nav_active = false;
                    state.smoothed_axes = [0.0; 6];
                    state.last_tick = None;
                    kill_nav_timer(state.hwnd);
                }
            }
        });
    }
    NL_NO_ERROR
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn test_navlib_abi_layouts_and_values() {
        assert_eq!(size_of::<NlAccessor>(), 32);
        assert_eq!(offset_of!(NlValue, val_type), 0);
        assert_eq!(offset_of!(NlValue, data), 8);
        assert_eq!(size_of::<NlValue>(), 136);

        assert!(NlValue::from_bool(true).as_bool());
        assert!(!NlValue::from_bool(false).as_bool());
        assert_eq!(NlValue::from_point3([1.0, 2.0, 3.0]).as_point3(), Some([1.0, 2.0, 3.0]));
        assert_eq!(
            NlValue::from_box([-1.0, -2.0, -3.0, 1.0, 2.0, 3.0]).as_box(),
            Some([-1.0, -2.0, -3.0, 1.0, 2.0, 3.0])
        );
        let id = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 5.0, 1.0,
        ];
        assert_eq!(NlValue::from_matrix(id).as_matrix(), Some(id));
    }

    #[test]
    fn test_lock_horizon_and_lifecycle() {
        unsafe {
            let mut nh: usize = 0;
            let app = CString::new("NomadTest").unwrap();
            assert_eq!(NlCreate(&mut nh, app.as_ptr(), std::ptr::null(), 0, std::ptr::null()), NL_NO_ERROR);
            assert_ne!(nh, 0);

            let key = CString::new("settings.LockHorizon").unwrap();
            let mut out = NlValue::default();
            assert_eq!(NlReadValue(nh, key.as_ptr(), &mut out), NL_NO_ERROR);
            assert!(!out.as_bool());

            let v_true = NlValue::from_bool(true);
            assert_eq!(NlWriteValue(nh, key.as_ptr(), &v_true), NL_NO_ERROR);
            assert_eq!(NlReadValue(nh, key.as_ptr(), &mut out), NL_NO_ERROR);
            assert!(out.as_bool());

            assert_eq!(NlClose(nh), NL_NO_ERROR);
        }
    }

    #[test]
    fn test_camera_step_math_orthonormal() {
        let start = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 5.0, 1.0,
        ];
        let step = step_camera_math(start, [0.0, 0.0, 0.0], [0.5, -0.4, 0.2, 0.3, 0.4, -0.2], 0.016, true, false);
        let r = [step.matrix[0], step.matrix[1], step.matrix[2]];
        let u = [step.matrix[4], step.matrix[5], step.matrix[6]];
        let b = [step.matrix[8], step.matrix[9], step.matrix[10]];
        let det = dot(r, cross(u, b));
        assert!((det - 1.0).abs() < 1e-9);
        assert!(dot(r, u).abs() < 1e-9);
        assert!(dot(r, b).abs() < 1e-9);
        assert!(step.pivot[0] < 0.0); // tx > 0 pans camera left (object moves right)
        assert!(step.pivot[1] > 0.0); // tz > 0 pans camera up
        assert!(step.zoom_factor > 1.0); // ty < 0 gives exp(+...) > 1.0 matching Blender add-on
    }

    #[test]
    fn test_pivot_view_offset_detection() {
        let view = ViewBasis {
            eye: [0.0, 0.0, 5.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            forward: [0.0, 0.0, -1.0],
        };

        // Centered in front
        let (behind, r) = pivot_view_offset(&view, [0.0, 0.0, 0.0], true, 0.42, 2.0);
        assert!(!behind);
        assert!(r < 1e-6);

        // Behind camera
        let (behind, r) = pivot_view_offset(&view, [0.0, 0.0, 6.0], true, 0.42, 2.0);
        assert!(behind);
        assert_eq!(r, 1.0);

        // Off-center past 0.18 re-acquire threshold
        let (behind, r) = pivot_view_offset(&view, [2.0, 0.0, 0.0], true, 0.42, 2.0);
        assert!(!behind);
        assert!(r > 0.18);

        // Orthographic off-center
        let (behind, r) = pivot_view_offset(&view, [1.0, 0.0, 0.0], false, 0.42, 2.0);
        assert!(!behind);
        assert!((r - 0.5).abs() < 1e-6);
    }
}
