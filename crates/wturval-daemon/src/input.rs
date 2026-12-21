use std::thread;
use std::time::Duration;

use wturval_core::config::{Action, MacroStep};
use wturval_core::pipeline::AxisValues;

/// Parses key names (e.g. "A", "Ctrl", "F1", "Space", "VolumeUp") into Windows virtual-key codes.
pub fn parse_vk(name: &str) -> Option<u16> {
    let clean = name.trim();
    if clean.len() == 1 {
        let ch = clean.bytes().next()?.to_ascii_uppercase();
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u16);
        }
    }

    match clean.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "lctrl" => Some(0x11),
        "shift" | "lshift" => Some(0x10),
        "alt" | "menu" | "lalt" => Some(0x12),
        "win" | "super" | "cmd" | "lwin" => Some(0x5B),
        "enter" | "return" => Some(0x0D),
        "esc" | "escape" => Some(0x1B),
        "tab" => Some(0x09),
        "space" => Some(0x20),
        "backspace" | "bs" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "insert" | "ins" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        "numpad0" => Some(0x60),
        "numpad1" => Some(0x61),
        "numpad2" => Some(0x62),
        "numpad3" => Some(0x63),
        "numpad4" => Some(0x64),
        "numpad5" => Some(0x65),
        "numpad6" => Some(0x66),
        "numpad7" => Some(0x67),
        "numpad8" => Some(0x68),
        "numpad9" => Some(0x69),
        "numpadadd" => Some(0x6B),
        "numpadsub" => Some(0x6D),
        "numpaddot" | "numpaddecimal" => Some(0x6E),
        "numpadmultiply" | "numpadmul" => Some(0x6A),
        "numpaddivide" => Some(0x6F),
        "slash" | "/" => Some(0xBF),
        "period" | "." => Some(0xBE),
        "comma" | "," => Some(0xBC),
        "minus" | "-" => Some(0xBD),
        "equal" | "=" => Some(0xBB),
        "semicolon" | ";" => Some(0xBA),
        "quote" | "'" => Some(0xDE),
        "backslash" | "\\" => Some(0xDC),
        "bracketleft" | "[" => Some(0xDB),
        "bracketright" | "]" => Some(0xDD),
        "backquote" | "~" => Some(0xC0),
        "volumemute" | "mute" => Some(0xAD),
        "volumedown" => Some(0xAE),
        "volumeup" => Some(0xAF),
        "medianext" | "next" => Some(0xB0),
        "mediaprev" | "prev" => Some(0xB1),
        "mediaplaypause" | "playpause" => Some(0xB3),
        _ => None,
    }
}

#[derive(Debug, Default)]
pub struct ScrollAccumulator {
    acc_x: f32,
    acc_y: f32,
}

impl ScrollAccumulator {
    /// Converts normalized 6DoF axes (translation + tilt) into discrete wheel delta ticks (`WHEEL_DELTA = 120` units).
    pub fn step(&mut self, axes: AxisValues, dt_secs: f32) -> (i32, i32) {
        let rate = 2400.0 * dt_secs.clamp(0.001, 0.1);
        let vx = (axes.tx + axes.ry).clamp(-1.5, 1.5);
        let vy = (axes.ty + axes.rx).clamp(-1.5, 1.5);
        self.acc_x += vx * rate;
        self.acc_y -= vy * rate;

        let dx = self.acc_x.trunc() as i32;
        let dy = self.acc_y.trunc() as i32;
        self.acc_x -= dx as f32;
        self.acc_y -= dy as f32;
        (dx, dy)
    }

    pub fn reset(&mut self) {
        self.acc_x = 0.0;
        self.acc_y = 0.0;
    }
}

#[derive(Default)]
pub struct InputEmulator {
    scroll: ScrollAccumulator,
}

impl InputEmulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_scroll(&mut self) {
        self.scroll.reset();
    }

    pub fn emit_2d_motion(&mut self, axes: AxisValues, dt_secs: f32) {
        let (dx, dy) = self.scroll.step(axes, dt_secs);
        if dx != 0 || dy != 0 {
            send_mouse_wheel(dx, dy);
        }
    }

    pub fn execute_action(&self, action: &Action) {
        match action {
            Action::Key { key } => {
                if let Some(vk) = parse_vk(key) {
                    send_combo(&[vk]);
                }
            }
            Action::Combo { keys } => {
                let vks: Vec<u16> = keys.iter().filter_map(|k| parse_vk(k)).collect();
                if !vks.is_empty() {
                    send_combo(&vks);
                }
            }
            Action::MouseClick { button } => {
                send_mouse_click(button);
            }
            Action::Macro { steps } => {
                let owned = steps.clone();
                thread::spawn(move || {
                    for step in owned {
                        match step {
                            MacroStep::Key { key } => {
                                if let Some(vk) = parse_vk(&key) {
                                    send_combo(&[vk]);
                                }
                            }
                            MacroStep::Combo { keys } => {
                                let vks: Vec<u16> = keys.iter().filter_map(|k| parse_vk(k)).collect();
                                if !vks.is_empty() {
                                    send_combo(&vks);
                                }
                            }
                            MacroStep::Delay { ms } => {
                                thread::sleep(Duration::from_millis(ms));
                            }
                        }
                    }
                });
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
fn send_combo(vks: &[u16]) {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };

    let mut inputs = Vec::with_capacity(vks.len() * 2);
    for &vk in vks {
        let mut inp: INPUT = unsafe { zeroed() };
        inp.r#type = INPUT_KEYBOARD;
        inp.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: 0,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        inputs.push(inp);
    }
    for &vk in vks.iter().rev() {
        let mut inp: INPUT = unsafe { zeroed() };
        inp.r#type = INPUT_KEYBOARD;
        inp.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        inputs.push(inp);
    }

    // SAFETY: `inputs` is a valid contiguous slice of initialized `INPUT` structs.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }
}

#[cfg(windows)]
fn send_mouse_click(button: &str) {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEINPUT,
    };

    let (down, up) = match button.to_ascii_lowercase().as_str() {
        "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    };

    let mut inputs: [INPUT; 2] = unsafe { zeroed() };
    for (i, flag) in [down, up].into_iter().enumerate() {
        inputs[i].r#type = INPUT_MOUSE;
        inputs[i].Anonymous = INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flag,
                time: 0,
                dwExtraInfo: 0,
            },
        };
    }

    // SAFETY: `inputs` is a valid 2-element array of initialized `INPUT` structs.
    unsafe {
        SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

#[cfg(windows)]
fn send_mouse_wheel(dx: i32, dy: i32) {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };

    let mut inputs = Vec::with_capacity(2);
    if dy != 0 {
        let mut inp: INPUT = unsafe { zeroed() };
        inp.r#type = INPUT_MOUSE;
        inp.Anonymous = INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: dy as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        inputs.push(inp);
    }
    if dx != 0 {
        let mut inp: INPUT = unsafe { zeroed() };
        inp.r#type = INPUT_MOUSE;
        inp.Anonymous = INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: dx as u32,
                dwFlags: MOUSEEVENTF_HWHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        inputs.push(inp);
    }

    if !inputs.is_empty() {
        // SAFETY: `inputs` is a valid contiguous slice of initialized `INPUT` structs.
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }
}

#[cfg(not(windows))]
fn send_combo(_vks: &[u16]) {
    // shortcut: macOS CGEvent keyboard backend will be added on macOS bring-up.
}

#[cfg(not(windows))]
fn send_mouse_click(_button: &str) {
    // shortcut: macOS CGEvent mouse backend will be added on macOS bring-up.
}

#[cfg(not(windows))]
fn send_mouse_wheel(_dx: i32, _dy: i32) {
    // shortcut: macOS CGEvent scroll backend will be added on macOS bring-up.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_vk_keys() {
        assert_eq!(parse_vk("Ctrl"), Some(0x11));
        assert_eq!(parse_vk("c"), Some(b'C' as u16));
        assert_eq!(parse_vk("F12"), Some(0x7B));
        assert_eq!(parse_vk("Space"), Some(0x20));
        assert_eq!(parse_vk("VolumeUp"), Some(0xAF));
        assert_eq!(parse_vk("Numpad7"), Some(0x67));
        assert_eq!(parse_vk("NumpadDot"), Some(0x6E));
        assert_eq!(parse_vk("NumpadMultiply"), Some(0x6A));
        assert_eq!(parse_vk("NumpadDivide"), Some(0x6F));
        assert_eq!(parse_vk(";"), Some(0xBA));
        assert_eq!(parse_vk("'"), Some(0xDE));
        assert_eq!(parse_vk("\\"), Some(0xDC));
        assert_eq!(parse_vk("/"), Some(0xBF));
        assert_eq!(parse_vk("."), Some(0xBE));
        assert_eq!(parse_vk("nonexistent_key"), None);
    }

    #[test]
    fn test_2d_scroll_accumulator() {
        let mut acc = ScrollAccumulator::default();
        let axes = AxisValues {
            tx: 0.5,
            ty: -1.0,
            ..Default::default()
        };
        let (dx, dy) = acc.step(axes, 0.02); // 2400 * 0.02 = 48
        assert_eq!(dx, 24);
        assert_eq!(dy, 48);

        acc.reset();
        let tilt_axes = AxisValues {
            rx: -0.5,
            ry: 0.25,
            ..Default::default()
        };
        let (dx_tilt, dy_tilt) = acc.step(tilt_axes, 0.02);
        assert_eq!(dx_tilt, 12);
        assert_eq!(dy_tilt, 24);

        acc.reset();
        let (dx2, dy2) = acc.step(AxisValues::default(), 0.02);
        assert_eq!((dx2, dy2), (0, 0));
    }
}
