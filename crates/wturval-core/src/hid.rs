use anyhow::{Context, Result};
use hidapi::{HidApi, HidDevice};

use crate::device::{find_profile, DeviceProfile};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HidEvent {
    Motion {
        tx: i16,
        ty: i16,
        tz: i16,
        rx: i16,
        ry: i16,
        rz: i16,
    },
    ButtonsMask {
        mask: u32,
        raw: Vec<u8>,
    },
    ButtonShort {
        codes: Vec<u8>,
        raw: Vec<u8>,
    },
    ButtonLong {
        codes: Vec<u8>,
        raw: Vec<u8>,
    },
    Unknown {
        report_id: u8,
        raw: Vec<u8>,
    },
}

/// Parses a raw HID input report (starting with the Report ID byte).
pub fn parse_hid_report(buf: &[u8]) -> Option<HidEvent> {
    let &report_id = buf.first()?;
    match report_id {
        0x01 if buf.len() >= 13 => {
            let axis = |idx: usize| -> i16 {
                let off = 1 + idx * 2;
                i16::from_le_bytes([buf[off], buf[off + 1]])
            };
            Some(HidEvent::Motion {
                tx: axis(0),
                ty: axis(1),
                tz: axis(2),
                rx: axis(3),
                ry: axis(4),
                rz: axis(5),
            })
        }
        0x03 => {
            let mut mask_bytes = [0u8; 4];
            let payload = &buf[1..];
            let take = payload.len().min(4);
            mask_bytes[..take].copy_from_slice(&payload[..take]);
            Some(HidEvent::ButtonsMask {
                mask: u32::from_le_bytes(mask_bytes),
                raw: buf.to_vec(),
            })
        }
        0x1C => {
            let codes = buf[1..].iter().copied().filter(|&b| b != 0).collect();
            Some(HidEvent::ButtonShort {
                codes,
                raw: buf.to_vec(),
            })
        }
        0x1D => {
            let codes = buf[1..].iter().copied().filter(|&b| b != 0).collect();
            Some(HidEvent::ButtonLong {
                codes,
                raw: buf.to_vec(),
            })
        }
        _ => Some(HidEvent::Unknown {
            report_id,
            raw: buf.to_vec(),
        }),
    }
}

pub struct HidController {
    profile: &'static DeviceProfile,
    device: HidDevice,
}

impl HidController {
    pub fn open(profile: &'static DeviceProfile) -> Result<Self> {
        let api = HidApi::new().context("failed to initialize hidapi")?;
        let mut fallback = None;

        for info in api.device_list() {
            if info.vendor_id() == profile.id.vid && info.product_id() == profile.id.pid {
                if info.usage_page() == profile.hid_usage_page && info.usage() == profile.hid_usage
                {
                    let device = info
                        .open_device(&api)
                        .with_context(|| format!("failed to open HID interface for {}", profile.name))?;
                    return Ok(Self { profile, device });
                }
                if fallback.is_none() {
                    fallback = Some(info);
                }
            }
        }

        if let Some(info) = fallback {
            let device = info
                .open_device(&api)
                .with_context(|| format!("failed to open fallback HID interface for {}", profile.name))?;
            return Ok(Self { profile, device });
        }

        anyhow::bail!(
            "{} (VID {:04X} PID {:04X}) not found on HID bus",
            profile.name,
            profile.id.vid,
            profile.id.pid
        )
    }

    pub fn profile(&self) -> &'static DeviceProfile {
        self.profile
    }

    pub fn read_event_timeout(&self, timeout_ms: i32) -> Result<Option<HidEvent>> {
        let mut buf = [0u8; 64];
        let n = self
            .device
            .read_timeout(&mut buf, timeout_ms)
            .context("HID read error")?;
        if n == 0 {
            return Ok(None);
        }
        Ok(parse_hid_report(&buf[..n]))
    }

    pub fn set_led(&self, mask: u8) -> Result<()> {
        let report_id = self
            .profile
            .led_report_id
            .context("device profile has no LED output report")?;
        let written = self
            .device
            .write(&[report_id, mask])
            .context("failed to write LED output report")?;
        if written == 0 {
            anyhow::bail!("LED output report wrote 0 bytes");
        }
        Ok(())
    }

    pub fn set_lcd_brightness(&self, percent: u8) -> Result<()> {
        let lcd = self
            .profile
            .lcd
            .context("device profile has no LCD specification")?;
        let clamped = percent.min(100);
        self.device
            .send_feature_report(&[lcd.brightness_feature_report, clamped])
            .context("failed to send LCD brightness feature report")?;
        Ok(())
    }
}

pub fn list_known_hid_devices() -> Result<Vec<String>> {
    let api = HidApi::new().context("failed to initialize hidapi")?;
    let mut out = Vec::new();
    for info in api.device_list() {
        if let Some(profile) = find_profile(info.vendor_id(), info.product_id()) {
            let product = info.product_string().unwrap_or(profile.name);
            let path = info.path().to_string_lossy();
            out.push(format!(
                "{} | VID={:04X} PID={:04X} UsagePage=0x{:04X} Usage=0x{:04X} If={} Path={}",
                product,
                info.vendor_id(),
                info.product_id(),
                info.usage_page(),
                info.usage(),
                info.interface_number(),
                path
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hid_6dof_and_buttons() {
        let mut motion = [0u8; 13];
        motion[0] = 0x01;
        motion[1..3].copy_from_slice(&(-350i16).to_le_bytes());
        motion[3..5].copy_from_slice(&120i16.to_le_bytes());
        motion[5..7].copy_from_slice(&350i16.to_le_bytes());
        motion[7..9].copy_from_slice(&(-12i16).to_le_bytes());
        motion[9..11].copy_from_slice(&0i16.to_le_bytes());
        motion[11..13].copy_from_slice(&42i16.to_le_bytes());

        assert_eq!(
            parse_hid_report(&motion),
            Some(HidEvent::Motion {
                tx: -350,
                ty: 120,
                tz: 350,
                rx: -12,
                ry: 0,
                rz: 42,
            })
        );

        let mask_pkt = [0x03, 0x05, 0x00, 0x02, 0x00];
        assert_eq!(
            parse_hid_report(&mask_pkt),
            Some(HidEvent::ButtonsMask {
                mask: 0x0002_0005,
                raw: mask_pkt.to_vec(),
            })
        );

        let short_pkt = [0x1C, 0x67, 0x00, 0x00];
        assert_eq!(
            parse_hid_report(&short_pkt),
            Some(HidEvent::ButtonShort {
                codes: vec![0x67],
                raw: short_pkt.to_vec(),
            })
        );

        let long_pkt = [0x1D, 0x0C, 0x00];
        assert_eq!(
            parse_hid_report(&long_pkt),
            Some(HidEvent::ButtonLong {
                codes: vec![0x0C],
                raw: long_pkt.to_vec(),
            })
        );
    }
}
