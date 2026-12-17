use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::device::Button;
use crate::hid::HidEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonActionEvent {
    Pressed(Button),
    Released(Button),
    ShortPress(Button),
    LongPress(Button),
}

#[derive(Debug)]
struct PendingLong {
    pressed_at: Instant,
    long_fired: bool,
}

/// Tracks physical button transitions for SpaceMouse Enterprise using `0x1C` (all 31 keys)
/// and hardware `0x1D` (view keys), ignoring duplicate `0x03` bitmask reports.
pub struct ButtonTracker {
    long_press_threshold: Duration,
    active_short: HashSet<Button>,
    active_hw_long: HashSet<Button>,
    pending_sw_long: HashMap<Button, PendingLong>,
}

impl ButtonTracker {
    pub fn new(long_press_ms: u64) -> Self {
        Self {
            long_press_threshold: Duration::from_millis(long_press_ms),
            active_short: HashSet::new(),
            active_hw_long: HashSet::new(),
            pending_sw_long: HashMap::new(),
        }
    }

    pub fn set_long_press_ms(&mut self, ms: u64) {
        self.long_press_threshold = Duration::from_millis(ms);
    }

    pub fn handle_hid_event<F>(
        &mut self,
        event: &HidEvent,
        now: Instant,
        has_sw_long_binding: F,
    ) -> Vec<ButtonActionEvent>
    where
        F: Fn(Button) -> bool,
    {
        let mut out = Vec::new();
        match event {
            // Report 0x03 only mirrors 20 of 31 buttons on Enterprise; 0x1C covers all 31.
            HidEvent::ButtonsMask { .. } | HidEvent::Motion { .. } | HidEvent::Unknown { .. } => {}
            HidEvent::ButtonLong { codes, .. } => {
                let next: HashSet<Button> = codes
                    .iter()
                    .filter_map(|&c| Button::from_enterprise_code(c))
                    .collect();
                for &btn in &next {
                    if !self.active_hw_long.contains(&btn) {
                        self.pending_sw_long.remove(&btn);
                        out.push(ButtonActionEvent::LongPress(btn));
                    }
                }
                self.active_hw_long = next;
            }
            HidEvent::ButtonShort { codes, .. } => {
                let next: HashSet<Button> = codes
                    .iter()
                    .filter_map(|&c| Button::from_enterprise_code(c))
                    .collect();

                // Newly pressed buttons.
                for &btn in &next {
                    if !self.active_short.contains(&btn) {
                        out.push(ButtonActionEvent::Pressed(btn));
                        // Keys with hardware 0x1D long-press never use software long-press timers.
                        let use_sw_timer =
                            btn.long_press_label().is_none() && has_sw_long_binding(btn);
                        if use_sw_timer {
                            self.pending_sw_long.insert(
                                btn,
                                PendingLong {
                                    pressed_at: now,
                                    long_fired: false,
                                },
                            );
                        } else {
                            out.push(ButtonActionEvent::ShortPress(btn));
                        }
                    }
                }

                // Released buttons.
                let released: Vec<Button> = self
                    .active_short
                    .iter()
                    .copied()
                    .filter(|b| !next.contains(b))
                    .collect();
                for btn in released {
                    if let Some(pending) = self.pending_sw_long.remove(&btn) {
                        if !pending.long_fired {
                            out.push(ButtonActionEvent::ShortPress(btn));
                        }
                    }
                    out.push(ButtonActionEvent::Released(btn));
                }

                self.active_short = next;
            }
        }
        out
    }

    pub fn poll_timeouts(&mut self, now: Instant) -> Vec<ButtonActionEvent> {
        let mut out = Vec::new();
        for (&btn, pending) in &mut self.pending_sw_long {
            if !pending.long_fired && now.duration_since(pending.pressed_at) >= self.long_press_threshold {
                pending.long_fired = true;
                out.push(ButtonActionEvent::LongPress(btn));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ignores_0x03_and_fires_immediate_short_without_long_binding() {
        let mut tracker = ButtonTracker::new(450);
        let t0 = Instant::now();

        let dup = HidEvent::ButtonsMask {
            mask: 0x01,
            raw: vec![0x03, 0x01],
        };
        assert!(tracker.handle_hid_event(&dup, t0, |_| false).is_empty());

        let press = HidEvent::ButtonShort {
            codes: vec![0x01], // Menu
            raw: vec![0x1C, 0x01],
        };
        let evs = tracker.handle_hid_event(&press, t0, |_| false);
        assert_eq!(
            evs,
            vec![
                ButtonActionEvent::Pressed(Button::Menu),
                ButtonActionEvent::ShortPress(Button::Menu),
            ]
        );

        let release = HidEvent::ButtonShort {
            codes: vec![],
            raw: vec![0x1C, 0x00],
        };
        assert_eq!(
            tracker.handle_hid_event(&release, t0 + Duration::from_millis(50), |_| false),
            vec![ButtonActionEvent::Released(Button::Menu)]
        );
    }

    #[test]
    fn test_hardware_long_press_0x1d_without_duplicate_short() {
        let mut tracker = ButtonTracker::new(450);
        let t0 = Instant::now();

        // Firmware fires 0x1D directly on held view key without sending 0x1C press.
        let hw_long = HidEvent::ButtonLong {
            codes: vec![0x09], // Roll -> Roll -90
            raw: vec![0x1D, 0x09],
        };
        assert_eq!(
            tracker.handle_hid_event(&hw_long, t0, |_| true),
            vec![ButtonActionEvent::LongPress(Button::Roll)]
        );

        let hw_release = HidEvent::ButtonLong {
            codes: vec![],
            raw: vec![0x1D, 0x00],
        };
        assert!(tracker.handle_hid_event(&hw_release, t0, |_| true).is_empty());
    }

    #[test]
    fn test_software_long_press_timer_and_early_release() {
        let mut tracker = ButtonTracker::new(400);
        let t0 = Instant::now();
        let has_long = |b: Button| b == Button::Key1;

        // Early release -> ShortPress on release
        let press = HidEvent::ButtonShort {
            codes: vec![0x0D],
            raw: vec![0x1C, 0x0D],
        };
        assert_eq!(
            tracker.handle_hid_event(&press, t0, has_long),
            vec![ButtonActionEvent::Pressed(Button::Key1)]
        );
        let release = HidEvent::ButtonShort {
            codes: vec![],
            raw: vec![0x1C, 0x00],
        };
        assert_eq!(
            tracker.handle_hid_event(&release, t0 + Duration::from_millis(150), has_long),
            vec![
                ButtonActionEvent::ShortPress(Button::Key1),
                ButtonActionEvent::Released(Button::Key1),
            ]
        );

        // Held past threshold -> LongPress from poll_timeouts, no ShortPress on release
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(
            tracker.handle_hid_event(&press, t1, has_long),
            vec![ButtonActionEvent::Pressed(Button::Key1)]
        );
        assert!(tracker
            .poll_timeouts(t1 + Duration::from_millis(300))
            .is_empty());
        assert_eq!(
            tracker.poll_timeouts(t1 + Duration::from_millis(450)),
            vec![ButtonActionEvent::LongPress(Button::Key1)]
        );
        assert_eq!(
            tracker.handle_hid_event(&release, t1 + Duration::from_millis(600), has_long),
            vec![ButtonActionEvent::Released(Button::Key1)]
        );
    }
}
