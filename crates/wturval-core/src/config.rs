use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::device::Button;
use crate::pipeline::AxisConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    #[default]
    Native3d,
    Emulate2d,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LcdStatusPosition {
    #[default]
    BottomLeft,
    BottomCenter,
    Top,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LcdConfig {
    /// Silent PWM software brightness multiplier (0.05..=1.0) while keeping HW backlight at 100%.
    pub soft_brightness: f32,
    /// Optional legacy hardware PWM mode (false = Silent PWM default).
    pub use_hw_pwm: bool,
    /// Hardware backlight percent when `use_hw_pwm == true` (otherwise 100% active / 0% sleep).
    pub hw_brightness: u8,
    /// Turn LCD backlight to 0% after this many seconds of inactivity (0 = never).
    pub idle_sleep_secs: u64,
    /// Also turn off the blue puck LED ring when entering idle sleep.
    pub idle_turn_off_led: bool,
    /// Position of the profile/layer/status strip relative to the 2x6 key grid.
    pub status_position: LcdStatusPosition,
    /// Base font size (px) for key labels on the 640x150 LCD.
    pub cell_label_px: f32,
    /// Font size (px) for key numbers 1..12 on the 640x150 LCD.
    pub cell_num_px: f32,
}

impl Default for LcdConfig {
    fn default() -> Self {
        Self {
            soft_brightness: 0.5,
            use_hw_pwm: false,
            hw_brightness: 100,
            idle_sleep_secs: 600,
            idle_turn_off_led: true,
            status_position: LcdStatusPosition::BottomLeft,
            cell_label_px: 18.0,
            cell_num_px: 13.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreensaverConfig {
    pub enabled: bool,
    /// Start slideshow after this many seconds of inactivity.
    pub start_after_secs: u64,
    /// Slide switch interval in seconds.
    pub interval_secs: u64,
    /// Maximum frame rate for animated GIF/video screensavers (1..=15 FPS).
    pub max_fps: u8,
    /// Image, GIF, video file, or folder paths to cycle through.
    pub paths: Vec<String>,
}

impl Default for ScreensaverConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            start_after_secs: 240,
            interval_secs: 15,
            max_fps: 12,
            paths: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum MacroStep {
    Key { key: String },
    Combo { keys: Vec<String> },
    Delay { ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    #[default]
    None,
    Key {
        key: String,
    },
    Combo {
        keys: Vec<String>,
    },
    Macro {
        steps: Vec<MacroStep>,
    },
    MouseClick {
        button: String,
    },
    SwitchLayer {
        index: usize,
    },
    NextLayer,
    ToggleLockRotation,
    ToggleLockTranslation,
    ToggleDominantAxis,
    ToggleLed,
    CycleSpeed,
    OpenConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ButtonBinding {
    pub short: Option<Action>,
    pub long: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LcdCellConfig {
    pub label: String,
    pub accent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LayerConfig {
    pub name: String,
    pub lcd_cells: Vec<LcdCellConfig>,
    pub bindings: HashMap<Button, ButtonBinding>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProfileConfig {
    pub name: String,
    /// Executable names (case-insensitive, e.g. `Plasticity.exe`). Empty = Desktop fallback.
    pub process_names: Vec<String>,
    pub output_mode: OutputMode,
    pub udp_port: Option<u16>,
    pub axis: AxisConfig,
    pub layers: Vec<LayerConfig>,
}

impl ProfileConfig {
    pub fn effective_udp_port(&self, default_port: u16) -> u16 {
        if let Some(p) = self.udp_port {
            return p;
        }
        if self.name.eq_ignore_ascii_case("godot") {
            return 38414;
        }
        if self.name.eq_ignore_ascii_case("plasticity") {
            return 38415;
        }
        if self.name.eq_ignore_ascii_case("nomad sculpt") || self.name.eq_ignore_ascii_case("nomad") {
            return 38416;
        }
        default_port
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub lcd: LcdConfig,
    pub screensaver: ScreensaverConfig,
    pub long_press_ms: u64,
    pub udp_port: u16,
    pub profiles: Vec<ProfileConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self::default_starter()
    }
}

fn cell(label: &str, accent: &str) -> LcdCellConfig {
    LcdCellConfig {
        label: label.to_string(),
        accent: Some(accent.to_string()),
    }
}

fn base_bindings() -> HashMap<Button, ButtonBinding> {
    let mut map = HashMap::new();
    map.insert(
        Button::Lock,
        ButtonBinding {
            short: Some(Action::ToggleLockRotation),
            long: Some(Action::ToggleDominantAxis),
        },
    );
    map.insert(
        Button::Menu,
        ButtonBinding {
            short: Some(Action::NextLayer),
            long: None,
        },
    );
    map
}

impl AppConfig {
    pub fn default_starter() -> Self {
        let desktop = ProfileConfig {
            name: "Desktop".to_string(),
            process_names: vec![],
            output_mode: OutputMode::Emulate2d,
            udp_port: None,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "2D / System".to_string(),
                lcd_cells: vec![
                    cell("Copy", "#3B82F6"),
                    cell("Paste", "#3B82F6"),
                    cell("Undo", "#F59E0B"),
                    cell("Redo", "#F59E0B"),
                    cell("Mute", "#EF4444"),
                    cell("Play", "#10B981"),
                    cell("Back", "#64748B"),
                    cell("Fwd", "#64748B"),
                    cell("Tab -", "#6366F1"),
                    cell("Tab +", "#6366F1"),
                    cell("LED", "#06B6D4"),
                    cell("Layer", "#8B5CF6"),
                ],
                bindings: {
                    let mut b = base_bindings();
                    b.insert(
                        Button::Key11,
                        ButtonBinding {
                            short: Some(Action::ToggleLed),
                            long: None,
                        },
                    );
                    b.insert(
                        Button::Key12,
                        ButtonBinding {
                            short: Some(Action::NextLayer),
                            long: None,
                        },
                    );
                    b
                },
            }],
        };

        let plasticity = ProfileConfig {
            name: "Plasticity".to_string(),
            process_names: vec!["Plasticity.exe".to_string(), "Plasticity".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: Some(38415),
            axis: AxisConfig::default(),
            layers: vec![
                LayerConfig {
                    name: "Modeling".to_string(),
                    lcd_cells: vec![
                        cell("Extrude", "#3B82F6"),
                        cell("Fillet", "#3B82F6"),
                        cell("Boolean", "#06B6D4"),
                        cell("Offset", "#10B981"),
                        cell("Join", "#10B981"),
                        cell("Slice", "#F59E0B"),
                        cell("Hide", "#64748B"),
                        cell("Isolate", "#64748B"),
                        cell("Mirror", "#8B5CF6"),
                        cell("Array", "#8B5CF6"),
                        cell("X-Ray", "#EC4899"),
                        cell("Speed", "#EAB308"),
                    ],
                    bindings: {
                        let mut b = base_bindings();
                        b.insert(
                            Button::Key12,
                            ButtonBinding {
                                short: Some(Action::CycleSpeed),
                                long: None,
                            },
                        );
                        b
                    },
                },
                LayerConfig {
                    name: "Views & Sys".to_string(),
                    lcd_cells: vec![
                        cell("Ortho", "#06B6D4"),
                        cell("Grid", "#64748B"),
                        cell("Snap", "#10B981"),
                        cell("Undo", "#F59E0B"),
                        cell("Redo", "#F59E0B"),
                        cell("Save", "#3B82F6"),
                        cell("Lock R", "#EF4444"),
                        cell("Lock T", "#EF4444"),
                        cell("Dom Ax", "#8B5CF6"),
                        cell("Speed", "#EAB308"),
                        cell("LED", "#06B6D4"),
                        cell("Layer", "#6366F1"),
                    ],
                    bindings: base_bindings(),
                },
            ],
        };

        let nomad = ProfileConfig {
            name: "Nomad Sculpt".to_string(),
            process_names: vec!["Nomad.exe".to_string(), "Nomad Sculpt".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: Some(38416),
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "Sculpt".to_string(),
                lcd_cells: vec![
                    cell("Clay", "#F97316"),
                    cell("Move", "#3B82F6"),
                    cell("Smooth", "#06B6D4"),
                    cell("Crease", "#EF4444"),
                    cell("Inflate", "#10B981"),
                    cell("Mask", "#8B5CF6"),
                    cell("Sym", "#EAB308"),
                    cell("Wire", "#64748B"),
                    cell("Voxel", "#EC4899"),
                    cell("Solo", "#6366F1"),
                    cell("Undo", "#F59E0B"),
                    cell("Redo", "#F59E0B"),
                ],
                bindings: base_bindings(),
            }],
        };

        let blender = ProfileConfig {
            name: "Blender".to_string(),
            process_names: vec!["blender.exe".to_string(), "Blender".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: None,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "Viewport".to_string(),
                lcd_cells: vec![
                    cell("Edit", "#F97316"),
                    cell("Wire", "#06B6D4"),
                    cell("X-Ray", "#8B5CF6"),
                    cell("Grab", "#3B82F6"),
                    cell("Rotate", "#10B981"),
                    cell("Scale", "#EAB308"),
                    cell("Local", "#64748B"),
                    cell("Cursor", "#EC4899"),
                    cell("Overlay", "#6366F1"),
                    cell("Undo", "#F59E0B"),
                    cell("Redo", "#F59E0B"),
                    cell("Render", "#EF4444"),
                ],
                bindings: base_bindings(),
            }],
        };

        let godot = ProfileConfig {
            name: "Godot".to_string(),
            process_names: vec![
                "Godot".to_string(),
                "Godot_v4".to_string(),
                "godot.exe".to_string(),
            ],
            output_mode: OutputMode::Native3d,
            udp_port: Some(38414),
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "3D Editor".to_string(),
                lcd_cells: vec![
                    cell("Select", "#3B82F6"),
                    cell("Move", "#10B981"),
                    cell("Rotate", "#F59E0B"),
                    cell("Scale", "#EC4899"),
                    cell("Local", "#64748B"),
                    cell("Snap", "#06B6D4"),
                    cell("Run", "#10B981"),
                    cell("Scene", "#8B5CF6"),
                    cell("Focus", "#6366F1"),
                    cell("Undo", "#F59E0B"),
                    cell("Save", "#3B82F6"),
                    cell("Speed", "#EAB308"),
                ],
                bindings: base_bindings(),
            }],
        };

        Self {
            lcd: LcdConfig::default(),
            screensaver: ScreensaverConfig::default(),
            long_press_ms: 450,
            udp_port: 38412,
            profiles: vec![desktop, plasticity, nomad, blender, godot],
        }
    }

    pub fn to_toml_string(&self) -> Result<String> {
        toml::to_string_pretty(self).context("failed to serialize config to TOML")
    }

    pub fn from_toml_str(s: &str) -> Result<Self> {
        toml::from_str(s).context("failed to parse TOML config")
    }

    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            let text = fs::read_to_string(path)
                .with_context(|| format!("failed to read config {}", path.display()))?;
            Self::from_toml_str(&text)
        } else {
            let cfg = Self::default_starter();
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, cfg.to_toml_string()?)
                .with_context(|| format!("failed to write starter config {}", path.display()))?;
            Ok(cfg)
        }
    }

    pub fn match_profile(&self, process_name: Option<&str>) -> &ProfileConfig {
        if let Some(proc_name) = process_name {
            let needle = proc_name.to_ascii_lowercase();
            if let Some(found) = self.profiles.iter().find(|p| {
                p.process_names
                    .iter()
                    .any(|pat| needle.contains(&pat.to_ascii_lowercase()))
            }) {
                return found;
            }
        }
        self.profiles
            .iter()
            .find(|p| p.process_names.is_empty())
            .unwrap_or(&self.profiles[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toml_roundtrip_and_profile_matching() {
        let cfg = AppConfig::default_starter();
        let toml_text = cfg.to_toml_string().unwrap();
        let parsed = AppConfig::from_toml_str(&toml_text).unwrap();
        assert_eq!(parsed, cfg);

        let p_prof = parsed.match_profile(Some("Plasticity.exe"));
        assert_eq!(p_prof.name, "Plasticity");
        assert_eq!(p_prof.effective_udp_port(parsed.udp_port), 38415);
        let n_prof = parsed.match_profile(Some("Nomad.exe"));
        assert_eq!(n_prof.name, "Nomad Sculpt");
        assert_eq!(n_prof.effective_udp_port(parsed.udp_port), 38416);
        let b_prof = parsed.match_profile(Some("blender.exe"));
        assert_eq!(b_prof.name, "Blender");
        assert_eq!(b_prof.effective_udp_port(parsed.udp_port), 38412);

        let g_prof = parsed.match_profile(Some("Godot_v4.3-stable_win64.exe"));
        assert_eq!(g_prof.name, "Godot");
        assert_eq!(g_prof.effective_udp_port(parsed.udp_port), 38414);
        assert_eq!(parsed.match_profile(Some("notepad.exe")).name, "Desktop");
        assert_eq!(parsed.match_profile(None).name, "Desktop");
    }
}
