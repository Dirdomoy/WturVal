#[cfg(windows)]
pub fn active_process_name() -> Option<String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    // SAFETY: Win32 handles and stack buffers are checked for null/error before use.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Some("<elevated>".to_string());
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return Some("<elevated>".to_string());
        }
        let os = OsString::from_wide(&buf[..len as usize]);
        Path::new(&os)
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
    }
}

#[cfg(windows)]
pub fn last_system_input_tick() -> Option<u32> {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `cbSize` is initialized to `size_of::<LASTINPUTINFO>()` and `info` is valid.
    unsafe {
        if GetLastInputInfo(&mut info) != 0 {
            Some(info.dwTime)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn last_system_input_tick() -> Option<u32> {
    None
}

#[cfg(not(windows))]
pub fn active_process_name() -> Option<String> {
    // shortcut: macOS NSWorkspace active-window watcher will be added on macOS bring-up.
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::last_system_input_tick;

    #[test]
    fn test_last_system_input_tick_returns_some() {
        assert!(last_system_input_tick().is_some());
    }
}
