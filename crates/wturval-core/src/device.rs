use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId {
    pub vid: u16,
    pub pid: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LcdSpec {
    pub width: u32,
    pub height: u32,
    pub interface_number: u8,
    pub bulk_out_ep: u8,
    pub brightness_feature_report: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceProfile {
    pub name: &'static str,
    pub id: DeviceId,
    pub hid_usage_page: u16,
    pub hid_usage: u16,
    pub axis_range: i16,
    pub led_report_id: Option<u8>,
    pub lcd: Option<LcdSpec>,
}

pub const SPACEMOUSE_ENTERPRISE: DeviceProfile = DeviceProfile {
    name: "3Dconnexion SpaceMouse Enterprise",
    id: DeviceId {
        vid: 0x256F,
        pid: 0xC633,
    },
    hid_usage_page: 0x0001,
    hid_usage: 0x0008,
    axis_range: 350,
    led_report_id: Some(0x04),
    lcd: Some(LcdSpec {
        width: 640,
        height: 150,
        interface_number: 0,
        bulk_out_ep: 0x01,
        brightness_feature_report: 0x11,
    }),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,
    Key10,
    Key11,
    Key12,
    Esc,
    Enter,
    Tab,
    Shift,
    Ctrl,
    Alt,
    Space,
    Menu,
    Delete,
    V1,
    V2,
    V3,
    Roll,
    Top,
    Lock,
    Front,
    Right,
    Iso1,
    Fit,
}

impl Button {
    pub const ALL: [Self; 31] = [
        Self::Key1,
        Self::Key2,
        Self::Key3,
        Self::Key4,
        Self::Key5,
        Self::Key6,
        Self::Key7,
        Self::Key8,
        Self::Key9,
        Self::Key10,
        Self::Key11,
        Self::Key12,
        Self::Esc,
        Self::Enter,
        Self::Tab,
        Self::Shift,
        Self::Ctrl,
        Self::Alt,
        Self::Space,
        Self::Menu,
        Self::Delete,
        Self::V1,
        Self::V2,
        Self::V3,
        Self::Roll,
        Self::Top,
        Self::Lock,
        Self::Front,
        Self::Right,
        Self::Iso1,
        Self::Fit,
    ];

    pub const ALL_FUNCTION_KEYS: [Self; 12] = [
        Self::Key1,
        Self::Key2,
        Self::Key3,
        Self::Key4,
        Self::Key5,
        Self::Key6,
        Self::Key7,
        Self::Key8,
        Self::Key9,
        Self::Key10,
        Self::Key11,
        Self::Key12,
    ];

    /// Maps a SpaceMouse Enterprise `ReportID 0x1C` / `0x1D` code to a physical button.
    pub const fn from_enterprise_code(code: u8) -> Option<Self> {
        match code {
            0x0D => Some(Self::Key1),
            0x0E => Some(Self::Key2),
            0x0F => Some(Self::Key3),
            0x10 => Some(Self::Key4),
            0x11 => Some(Self::Key5),
            0x12 => Some(Self::Key6),
            0x13 => Some(Self::Key7),
            0x14 => Some(Self::Key8),
            0x15 => Some(Self::Key9),
            0x16 => Some(Self::Key10),
            0x4D => Some(Self::Key11),
            0x4E => Some(Self::Key12),
            0x17 => Some(Self::Esc),
            0x24 => Some(Self::Enter),
            0xAF => Some(Self::Tab),
            0x19 => Some(Self::Shift),
            0x1A => Some(Self::Ctrl),
            0x18 => Some(Self::Alt),
            0xB0 => Some(Self::Space),
            0x01 => Some(Self::Menu),
            0x25 => Some(Self::Delete),
            0x67 => Some(Self::V1),
            0x68 => Some(Self::V2),
            0x69 => Some(Self::V3),
            0x09 => Some(Self::Roll),
            0x03 => Some(Self::Top),
            0x1B => Some(Self::Lock),
            0x06 => Some(Self::Front),
            0x05 => Some(Self::Right),
            0x0B => Some(Self::Iso1),
            0x02 => Some(Self::Fit),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Key1 => "1",
            Self::Key2 => "2",
            Self::Key3 => "3",
            Self::Key4 => "4",
            Self::Key5 => "5",
            Self::Key6 => "6",
            Self::Key7 => "7",
            Self::Key8 => "8",
            Self::Key9 => "9",
            Self::Key10 => "10",
            Self::Key11 => "11",
            Self::Key12 => "12",
            Self::Esc => "ESC",
            Self::Enter => "ENTER",
            Self::Tab => "TAB",
            Self::Shift => "SHIFT",
            Self::Ctrl => "CTRL",
            Self::Alt => "ALT",
            Self::Space => "SPACE",
            Self::Menu => "MENU",
            Self::Delete => "DELETE",
            Self::V1 => "V1",
            Self::V2 => "V2",
            Self::V3 => "V3",
            Self::Roll => "Roll +90",
            Self::Top => "Top",
            Self::Lock => "Lock",
            Self::Front => "Front",
            Self::Right => "Right",
            Self::Iso1 => "ISO1",
            Self::Fit => "Fit",
        }
    }

    /// Returns `Some(0..=11)` for the 12 LCD function keys, or `None` for the 19 fixed keys.
    pub const fn function_index(self) -> Option<usize> {
        match self {
            Self::Key1 => Some(0),
            Self::Key2 => Some(1),
            Self::Key3 => Some(2),
            Self::Key4 => Some(3),
            Self::Key5 => Some(4),
            Self::Key6 => Some(5),
            Self::Key7 => Some(6),
            Self::Key8 => Some(7),
            Self::Key9 => Some(8),
            Self::Key10 => Some(9),
            Self::Key11 => Some(10),
            Self::Key12 => Some(11),
            _ => None,
        }
    }

    pub const fn is_function_key(self) -> bool {
        self.function_index().is_some()
    }

    /// Canonical bit index (0..31) matching `Button::ALL` order for compact telemetry masks.
    pub const fn bit_index(self) -> u8 {
        match self {
            Self::Key1 => 0,
            Self::Key2 => 1,
            Self::Key3 => 2,
            Self::Key4 => 3,
            Self::Key5 => 4,
            Self::Key6 => 5,
            Self::Key7 => 6,
            Self::Key8 => 7,
            Self::Key9 => 8,
            Self::Key10 => 9,
            Self::Key11 => 10,
            Self::Key12 => 11,
            Self::Esc => 12,
            Self::Enter => 13,
            Self::Tab => 14,
            Self::Shift => 15,
            Self::Ctrl => 16,
            Self::Alt => 17,
            Self::Space => 18,
            Self::Menu => 19,
            Self::Delete => 20,
            Self::V1 => 21,
            Self::V2 => 22,
            Self::V3 => 23,
            Self::Roll => 24,
            Self::Top => 25,
            Self::Lock => 26,
            Self::Front => 27,
            Self::Right => 28,
            Self::Iso1 => 29,
            Self::Fit => 30,
        }
    }

    pub fn mask_from_codes(codes: &[u8]) -> u32 {
        let mut mask = 0u32;
        for &code in codes {
            if let Some(btn) = Self::from_enterprise_code(code) {
                mask |= 1u32 << btn.bit_index();
            }
        }
        mask
    }

    /// Maps raw SpaceMouse Enterprise `ReportID 0x03` 32-bit hardware button mask
    /// (where bit `b` corresponds to enterprise code `b + 1`) into canonical `Button::bit_index` mask.
    pub fn mask_from_hid03(hid03_mask: u32) -> u32 {
        let mut mask = 0u32;
        for bit in 0..32u8 {
            if ((hid03_mask >> bit) & 1) != 0 {
                if let Some(btn) = Self::from_enterprise_code(bit + 1) {
                    mask |= 1u32 << btn.bit_index();
                }
            }
        }
        mask
    }

    /// Label for hardware `ReportID 0x1D` long press on Enterprise view keys.
    pub const fn long_press_label(self) -> Option<&'static str> {
        match self {
            Self::Roll => Some("Roll -90"),
            Self::Top => Some("Bottom"),
            Self::Front => Some("Back"),
            Self::Right => Some("Left"),
            Self::Iso1 => Some("ISO2"),
            _ => None,
        }
    }
}

pub const KNOWN_DEVICES: &[DeviceProfile] = &[SPACEMOUSE_ENTERPRISE];

pub fn find_profile(vid: u16, pid: u16) -> Option<&'static DeviceProfile> {
    KNOWN_DEVICES
        .iter()
        .find(|p| p.id.vid == vid && p.id.pid == pid)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn test_enterprise_all_31_buttons_unique() {
        let codes: [u8; 31] = [
            0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x4D, 0x4E, 0x17, 0x24,
            0xAF, 0x19, 0x1A, 0x18, 0xB0, 0x01, 0x25, 0x67, 0x68, 0x69, 0x09, 0x03, 0x1B, 0x06,
            0x05, 0x0B, 0x02,
        ];
        let mut buttons = HashSet::new();
        for code in codes {
            let btn = Button::from_enterprise_code(code)
                .unwrap_or_else(|| panic!("missing mapping for code 0x{code:02X}"));
            assert!(buttons.insert(btn), "duplicate button for code 0x{code:02X}");
        }
        assert_eq!(buttons.len(), 31);
        assert_eq!(Button::Roll.long_press_label(), Some("Roll -90"));
        assert_eq!(Button::Key1.long_press_label(), None);

        for (idx, &btn) in Button::ALL.iter().enumerate() {
            assert_eq!(btn.bit_index() as usize, idx);
        }
        let mask = Button::mask_from_codes(&[0x0D, 0x01, 0x02]);
        assert_eq!(
            mask,
            (1u32 << Button::Key1.bit_index())
                | (1u32 << Button::Menu.bit_index())
                | (1u32 << Button::Fit.bit_index())
        );

        let hid03 = (1u32 << 0)
            | (1u32 << 2)
            | (1u32 << 5)
            | (1u32 << 8)
            | (1u32 << 12)
            | (1u32 << 26);
        assert_eq!(
            Button::mask_from_hid03(hid03),
            (1u32 << Button::Menu.bit_index())
                | (1u32 << Button::Top.bit_index())
                | (1u32 << Button::Front.bit_index())
                | (1u32 << Button::Roll.bit_index())
                | (1u32 << Button::Key1.bit_index())
                | (1u32 << Button::Lock.bit_index())
        );
    }
}
