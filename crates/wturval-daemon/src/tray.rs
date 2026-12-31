use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::ipc::IpcCommand;

fn build_tray_icon_rgba() -> Icon {
    let size = 16usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32) - 7.5;
            let dy = (y as f32) - 7.5;
            let r = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;
            if y <= 2 && (7..=8).contains(&x) {
                // Crimson King Spoke pip (#932B35)
                rgba[idx] = 147;
                rgba[idx + 1] = 43;
                rgba[idx + 2] = 53;
                rgba[idx + 3] = 255;
            } else if (4.2..=6.8).contains(&r) {
                // Admiralty brass ring (#ECCF68)
                rgba[idx] = 236;
                rgba[idx + 1] = 207;
                rgba[idx + 2] = 104;
                rgba[idx + 3] = 255;
            } else if r < 4.2 {
                // Dark oak center (#140D09)
                rgba[idx] = 20;
                rgba[idx + 1] = 13;
                rgba[idx + 2] = 9;
                rgba[idx + 3] = 255;
            }
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).expect("valid 16x16 tray icon")
}

pub fn run_tray_loop(
    config_path: &Path,
    tx: Sender<IpcCommand>,
    shutdown: Arc<AtomicBool>,
    is_ru: bool,
) -> Result<()> {
    let menu = Menu::new();
    let status_item = MenuItem::new(
        if is_ru {
            "WturVal — работает"
        } else {
            "WturVal — Running"
        },
        false,
        None,
    );
    let open_gui_item = MenuItem::new(
        if is_ru {
            "Открыть WturVal"
        } else {
            "Open WturVal"
        },
        true,
        None,
    );
    let open_cfg_item = MenuItem::new(
        if is_ru {
            "Открыть config.toml"
        } else {
            "Open config.toml"
        },
        true,
        None,
    );
    let reload_item = MenuItem::new(
        if is_ru {
            "Перезагрузить конфиг"
        } else {
            "Reload config"
        },
        true,
        None,
    );
    let toggle_led_item = MenuItem::new(
        if is_ru {
            "Подсветка LED"
        } else {
            "Toggle LED ring"
        },
        true,
        None,
    );
    let exit_item = MenuItem::new(if is_ru { "Выход" } else { "Exit" }, true, None);

    menu.append(&status_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&open_gui_item)?;
    menu.append(&open_cfg_item)?;
    menu.append(&reload_item)?;
    menu.append(&toggle_led_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&exit_item)?;

    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("WturVal — SpaceMouse Enterprise")
        .with_icon(build_tray_icon_rgba())
        .build()?;

    let open_gui_id = open_gui_item.id().clone();
    let open_id = open_cfg_item.id().clone();
    let reload_id = reload_item.id().clone();
    let led_id = toggle_led_item.id().clone();
    let exit_id = exit_item.id().clone();
    let menu_rx = MenuEvent::receiver();
    let tray_rx = TrayIconEvent::receiver();

    while !shutdown.load(Ordering::Relaxed) {
        pump_os_messages();
        while let Ok(ev) = tray_rx.try_recv() {
            match ev {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    launch_configurator_or_config(config_path);
                }
                _ => {}
            }
        }
        while let Ok(ev) = menu_rx.try_recv() {
            if ev.id == exit_id {
                close_existing_gui_window();
                shutdown.store(true, Ordering::Relaxed);
                let _ = tx.send(IpcCommand::Shutdown);
                return Ok(());
            } else if ev.id == reload_id {
                let _ = tx.send(IpcCommand::ReloadConfig);
            } else if ev.id == led_id {
                let _ = tx.send(IpcCommand::ToggleLed);
            } else if ev.id == open_gui_id {
                launch_configurator_or_config(config_path);
            } else if ev.id == open_id {
                open_in_shell(config_path);
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

#[cfg(windows)]
fn pump_os_messages() {
    use std::mem::zeroed;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    unsafe {
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn pump_os_messages() {}

#[cfg(windows)]
fn focus_existing_gui_window() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let wide_title: Vec<u16> = "WturVal — SpaceMouse Enterprise"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide_title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

#[cfg(not(windows))]
fn focus_existing_gui_window() -> bool {
    false
}

#[cfg(windows)]
fn close_existing_gui_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

    let wide_title: Vec<u16> = "WturVal — SpaceMouse Enterprise"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide_title.as_ptr());
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

#[cfg(not(windows))]
fn close_existing_gui_window() {}

pub(crate) fn launch_configurator_or_config(config_path: &Path) {
    if focus_existing_gui_window() {
        return;
    }

    static LAST_SPAWN: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let lock = LAST_SPAWN.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        let now = Instant::now();
        if guard.is_some_and(|prev| now.duration_since(prev) < Duration::from_secs(1)) {
            return;
        }
        *guard = Some(now);
    }

    let exe_names: &[&str] = if cfg!(windows) {
        &["WturVal.exe", "wturval-gui.exe"]
    } else {
        &["WturVal", "wturval-gui"]
    };
    if let Ok(curr) = std::env::current_exe() {
        if let Some(dir) = curr.parent() {
            for exe_name in exe_names {
                let candidates = [
                    dir.join(exe_name),
                    dir.join("..")
                        .join("..")
                        .join("crates")
                        .join("wturval-gui")
                        .join("src-tauri")
                        .join("target")
                        .join("release")
                        .join(exe_name),
                ];
                for candidate in candidates {
                    if candidate.is_file() && std::process::Command::new(&candidate).spawn().is_ok()
                    {
                        return;
                    }
                }
            }
        }
    }
    open_in_shell(config_path);
}

fn open_in_shell(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}
