use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsdRequest {
    pub profile: String,
    pub layer: String,
    pub badge: String,
    pub is_global_overlay: bool,
}

#[derive(Clone)]
pub struct OsdNotifier {
    tx: Sender<OsdRequest>,
}

impl OsdNotifier {
    pub fn spawn(shutdown: Arc<AtomicBool>) -> Self {
        let (tx, rx) = mpsc::channel::<OsdRequest>();
        thread::Builder::new()
            .name("wturval-osd".to_string())
            .spawn(move || run_osd_worker(rx, shutdown))
            .ok();
        Self { tx }
    }

    pub fn show(&self, req: OsdRequest) {
        let _ = self.tx.send(req);
    }
}

#[cfg(windows)]
fn run_osd_worker(rx: Receiver<OsdRequest>, shutdown: Arc<AtomicBool>) {
    use std::mem::{size_of, zeroed};
    use std::ptr::{copy_nonoverlapping, null_mut};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
        MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, MONITORINFO,
        MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
        PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow, SystemParametersInfoW,
        TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, PM_REMOVE, SPI_GETWORKAREA,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
        ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use wturval_core::lcd_render::render_osd_toast_bgra;

    unsafe extern "system" fn osd_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn pump_messages() {
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn active_work_area() -> RECT {
        unsafe {
            let fg = GetForegroundWindow();
            if !fg.is_null() {
                let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                if !hmon.is_null() {
                    let mut mi: MONITORINFO = zeroed();
                    mi.cbSize = size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        return mi.rcWork;
                    }
                }
            }
            let mut rc: RECT = zeroed();
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut rc as *mut RECT).cast(), 0) != 0 {
                return rc;
            }
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    }

    struct DIBSurface {
        w: i32,
        h: i32,
        mem_dc: windows_sys::Win32::Graphics::Gdi::HDC,
        bmp: windows_sys::Win32::Graphics::Gdi::HBITMAP,
        old_obj: windows_sys::Win32::Graphics::Gdi::HGDIOBJ,
    }

    impl DIBSurface {
        fn from_bgra(w: u32, h: u32, bgra: &[u8]) -> Option<Self> {
            unsafe {
                let screen_dc = GetDC(null_mut());
                let mem_dc = CreateCompatibleDC(screen_dc);
                ReleaseDC(null_mut(), screen_dc);
                if mem_dc.is_null() {
                    return None;
                }
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        biSizeImage: 0,
                        biXPelsPerMeter: 0,
                        biYPelsPerMeter: 0,
                        biClrUsed: 0,
                        biClrImportant: 0,
                    },
                    bmiColors: [zeroed()],
                };
                let mut bits: *mut std::ffi::c_void = null_mut();
                let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if bmp.is_null() || bits.is_null() {
                    DeleteDC(mem_dc);
                    return None;
                }
                copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
                let old_obj = SelectObject(mem_dc, bmp);
                Some(Self {
                    w: w as i32,
                    h: h as i32,
                    mem_dc,
                    bmp,
                    old_obj,
                })
            }
        }
    }

    impl Drop for DIBSurface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.mem_dc, self.old_obj);
                DeleteObject(self.bmp);
                DeleteDC(self.mem_dc);
            }
        }
    }

    let class_name: Vec<u16> = "WturValLayerOsd\0".encode_utf16().collect();
    let hinstance = unsafe { GetModuleHandleW(null_mut()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(osd_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null_mut(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe { RegisterClassW(&wc) };

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP,
            0,
            0,
            240,
            66,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let mut active_surface: Option<DIBSurface> = None;
    let mut shown_at: Option<Instant> = None;
    let mut visible = false;
    let mut pos_x = 0i32;
    let mut pos_y = 0i32;

    const FADE_IN_MS: f32 = 100.0;
    const HOLD_END_MS: f32 = 1700.0;
    const TOTAL_MS: f32 = 1950.0;

    while !shutdown.load(Ordering::Relaxed) {
        pump_messages();
        let next_req = if visible {
            let mut latest = None;
            while let Ok(r) = rx.try_recv() {
                latest = Some(r);
            }
            latest
        } else {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(first) => {
                    let mut latest = first;
                    while let Ok(r) = rx.try_recv() {
                        latest = r;
                    }
                    Some(latest)
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };

        if let Some(req) = next_req {
            if let Some((w, h, bgra)) =
                render_osd_toast_bgra(&req.profile, &req.layer, &req.badge, req.is_global_overlay)
            {
                if let Some(surf) = DIBSurface::from_bgra(w, h, &bgra) {
                    let work = active_work_area();
                    pos_x = (work.right - (w as i32) - 24).max(work.left);
                    pos_y = (work.bottom - (h as i32) - 24).max(work.top);
                    active_surface = Some(surf);
                    shown_at = Some(Instant::now());
                    if !visible {
                        unsafe {
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                pos_x,
                                pos_y,
                                w as i32,
                                h as i32,
                                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW,
                            );
                        }
                        visible = true;
                    }
                }
            }
        }

        if visible {
            if let (Some(surf), Some(t0)) = (active_surface.as_ref(), shown_at) {
                let elapsed = t0.elapsed().as_secs_f32() * 1000.0;
                if elapsed >= TOTAL_MS {
                    unsafe { ShowWindow(hwnd, SW_HIDE) };
                    visible = false;
                    active_surface = None;
                    shown_at = None;
                    continue;
                }
                let alpha = if elapsed < FADE_IN_MS {
                    ((elapsed / FADE_IN_MS) * 255.0).round().clamp(0.0, 255.0) as u8
                } else if elapsed < HOLD_END_MS {
                    255
                } else {
                    (((TOTAL_MS - elapsed) / (TOTAL_MS - HOLD_END_MS)) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                let dst_pt = POINT { x: pos_x, y: pos_y };
                let size = SIZE {
                    cx: surf.w,
                    cy: surf.h,
                };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                unsafe {
                    UpdateLayeredWindow(
                        hwnd,
                        null_mut(),
                        &dst_pt,
                        &size,
                        surf.mem_dc,
                        &src_pt,
                        0,
                        &blend,
                        ULW_ALPHA,
                    );
                }
            }
            thread::sleep(Duration::from_millis(16));
        }
    }

    unsafe { DestroyWindow(hwnd) };
}

#[cfg(not(windows))]
fn run_osd_worker(rx: Receiver<OsdRequest>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::Relaxed) {
        if let Err(mpsc::RecvTimeoutError::Disconnected) =
            rx.recv_timeout(Duration::from_millis(250))
        {
            break;
        }
    }
}
