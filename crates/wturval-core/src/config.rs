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
    #[serde(alias = "bottom_left")]
    Top,
    #[serde(alias = "bottom_center")]
    TopCenter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LcdTheme {
    #[default]
    Admiralty,
    Classic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LcdMode {
    #[default]
    Keys,
    Media,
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
    /// Visual theme for the built-in 640x150 LCD grid.
    pub theme: LcdTheme,
    /// Animated Gerstner wave frame rate for the Admiralty theme (0 = static, 1..=5 FPS hardware limit).
    pub wave_fps: u8,
    /// Frame rate for the Now Playing + Waveform LCD mode (1..=12 FPS hardware limit).
    pub media_fps: u8,
    /// Base font size (px) for key labels on the 640x150 LCD.
    pub cell_label_px: f32,
    /// Font size (px) for key numbers 1..12 on the 640x150 LCD (0 = hide buoy dot).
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
            status_position: LcdStatusPosition::Top,
            theme: LcdTheme::Admiralty,
            wave_fps: 5,
            media_fps: 10,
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
    ToggleGlobalLayer {
        index: usize,
    },
    NextLayer,
    ToggleLockRotation,
    ToggleLockTranslation,
    ToggleDominantAxis,
    ToggleLed,
    CycleSpeed,
    OpenConfig,
    ToggleLcdMode { mode: LcdMode },
    CycleLcdMode,
}

impl Action {
    pub const fn is_active(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub const fn is_layer_switch(&self) -> bool {
        matches!(
            self,
            Self::NextLayer | Self::SwitchLayer { .. } | Self::ToggleGlobalLayer { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ButtonBinding {
    pub short: Option<Action>,
    pub long: Option<Action>,
}

impl ButtonBinding {
    pub fn has_layer_switch(&self) -> bool {
        self.short.as_ref().is_some_and(Action::is_layer_switch)
            || self.long.as_ref().is_some_and(Action::is_layer_switch)
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LcdCellConfig {
    pub label: String,
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub icon_bg: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inherit_global: bool,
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
    /// Executable names (case-insensitive, e.g. `Plasticity.exe`). Empty = Global fallback.
    pub process_names: Vec<String>,
    pub output_mode: OutputMode,
    pub udp_port: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inherit_curve: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inherit_axes: bool,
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

fn default_language() -> String {
    "ru".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_language")]
    pub language: String,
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
        icon: None,
        icon_bg: false,
        inherit_global: false,
    }
}

fn short_act(action: Action) -> ButtonBinding {
    ButtonBinding {
        short: Some(action),
        long: None,
    }
}

fn key_act(key: &str) -> ButtonBinding {
    short_act(Action::Key {
        key: key.to_string(),
    })
}

fn combo_act(keys: &[&str]) -> ButtonBinding {
    short_act(Action::Combo {
        keys: keys.iter().map(|s| (*s).to_string()).collect(),
    })
}

fn base_bindings() -> HashMap<Button, ButtonBinding> {
    let mut map = HashMap::new();
    map.insert(Button::Esc, key_act("Esc"));
    map.insert(Button::Enter, key_act("Enter"));
    map.insert(Button::Tab, key_act("Tab"));
    map.insert(Button::Delete, key_act("Delete"));
    map.insert(Button::Space, key_act("Space"));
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
            long: Some(Action::OpenConfig),
        },
    );
    map
}

fn bind_numpad_views(b: &mut HashMap<Button, ButtonBinding>, fit_key: &str, add_iso: bool) {
    b.insert(
        Button::Top,
        ButtonBinding {
            short: Some(Action::Key { key: "Numpad7".to_string() }),
            long: Some(Action::Combo { keys: vec!["Ctrl".to_string(), "Numpad7".to_string()] }),
        },
    );
    b.insert(
        Button::Front,
        ButtonBinding {
            short: Some(Action::Key { key: "Numpad1".to_string() }),
            long: Some(Action::Combo { keys: vec!["Ctrl".to_string(), "Numpad1".to_string()] }),
        },
    );
    b.insert(
        Button::Right,
        ButtonBinding {
            short: Some(Action::Key { key: "Numpad3".to_string() }),
            long: Some(Action::Combo { keys: vec!["Ctrl".to_string(), "Numpad3".to_string()] }),
        },
    );
    b.insert(Button::Fit, key_act(fit_key));
    if add_iso {
        b.insert(Button::Iso1, key_act("Numpad0"));
    }
}

impl AppConfig {
    pub fn default_starter() -> Self {
        let global = ProfileConfig {
            name: "Global".to_string(),
            process_names: vec![],
            output_mode: OutputMode::Emulate2d,
            udp_port: None,
            inherit_curve: false,
            inherit_axes: false,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "2D / System".to_string(),
                lcd_cells: vec![
                    cell("Copy", "#ECCF68"),
                    cell("Paste", "#ECCF68"),
                    cell("Undo", "#FEBC90"),
                    cell("Redo", "#FEBC90"),
                    cell("Mute", "#932B35"),
                    cell("Play", "#4EA89B"),
                    cell("Back", "#4EA89B"),
                    cell("Fwd", "#4EA89B"),
                    cell("Tab -", "#ECCF68"),
                    cell("Tab +", "#ECCF68"),
                    cell("LED", "#4EA89B"),
                    cell("Layer", "#ECCF68"),
                ],
                bindings: {
                    let mut b = base_bindings();
                    b.insert(Button::Key1, combo_act(&["Ctrl", "C"]));
                    b.insert(Button::Key2, combo_act(&["Ctrl", "V"]));
                    b.insert(Button::Key3, combo_act(&["Ctrl", "Z"]));
                    b.insert(Button::Key4, combo_act(&["Ctrl", "Shift", "Z"]));
                    b.insert(Button::Key5, key_act("VolumeMute"));
                    b.insert(Button::Key6, key_act("MediaPlayPause"));
                    b.insert(Button::Key7, combo_act(&["Alt", "Left"]));
                    b.insert(Button::Key8, combo_act(&["Alt", "Right"]));
                    b.insert(Button::Key9, combo_act(&["Ctrl", "Shift", "Tab"]));
                    b.insert(Button::Key10, combo_act(&["Ctrl", "Tab"]));
                    b.insert(Button::Key11, short_act(Action::ToggleLed));
                    b.insert(Button::Key12, short_act(Action::NextLayer));
                    b
                },
            }],
        };

        let plasticity = ProfileConfig {
            name: "Plasticity".to_string(),
            process_names: vec!["Plasticity.exe".to_string(), "Plasticity".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: Some(38415),
            inherit_curve: true,
            inherit_axes: true,
            axis: AxisConfig::default(),
            layers: vec![
                LayerConfig {
                    name: "Modeling".to_string(),
                    lcd_cells: vec![
                        cell("Extrude", "#ECCF68"),
                        cell("Fillet", "#ECCF68"),
                        cell("Boolean", "#4EA89B"),
                        cell("Offset", "#4EA89B"),
                        cell("Join", "#4EA89B"),
                        cell("Slice", "#FEBC90"),
                        cell("Hide", "#FEBC90"),
                        cell("Isolate", "#FEBC90"),
                        cell("Mirror", "#ECCF68"),
                        cell("Array", "#ECCF68"),
                        cell("X-Ray", "#932B35"),
                        cell("Speed", "#ECCF68"),
                    ],
                    bindings: {
                        let mut b = HashMap::new();
                        b.insert(Button::Key1, key_act("E"));
                        b.insert(Button::Key2, key_act("B"));
                        b.insert(Button::Key3, key_act("Q"));
                        b.insert(Button::Key4, key_act("O"));
                        b.insert(Button::Key5, key_act("J"));
                        b.insert(Button::Key6, key_act("C"));
                        b.insert(Button::Key7, key_act("H"));
                        b.insert(Button::Key8, combo_act(&["Shift", "H"]));
                        b.insert(Button::Key9, combo_act(&["Alt", "X"]));
                        b.insert(Button::Key10, combo_act(&["Shift", "D"]));
                        b.insert(Button::Key11, combo_act(&["Alt", "Z"]));
                        b.insert(Button::Key12, short_act(Action::CycleSpeed));
                        bind_numpad_views(&mut b, "/", true);
                        b
                    },
                },
                LayerConfig {
                    name: "Views & Sys".to_string(),
                    lcd_cells: vec![
                        cell("Ortho", "#4EA89B"),
                        cell("Grid", "#FEBC90"),
                        cell("Snap", "#4EA89B"),
                        cell("Undo", "#FEBC90"),
                        cell("Redo", "#FEBC90"),
                        cell("Save", "#ECCF68"),
                        cell("Lock R", "#932B35"),
                        cell("Lock T", "#932B35"),
                        cell("Dom Ax", "#ECCF68"),
                        cell("Speed", "#ECCF68"),
                        cell("LED", "#4EA89B"),
                        cell("Layer", "#ECCF68"),
                    ],
                    bindings: {
                        let mut b = HashMap::new();
                        b.insert(Button::Key1, key_act("Numpad5"));
                        b.insert(Button::Key2, key_act("G"));
                        b.insert(Button::Key3, key_act("N"));
                        b.insert(Button::Key4, combo_act(&["Ctrl", "Z"]));
                        b.insert(Button::Key5, combo_act(&["Ctrl", "Shift", "Z"]));
                        b.insert(Button::Key6, combo_act(&["Ctrl", "S"]));
                        b.insert(Button::Key7, short_act(Action::ToggleLockRotation));
                        b.insert(Button::Key8, short_act(Action::ToggleLockTranslation));
                        b.insert(Button::Key9, short_act(Action::ToggleDominantAxis));
                        b.insert(Button::Key10, short_act(Action::CycleSpeed));
                        b.insert(Button::Key11, short_act(Action::ToggleLed));
                        b.insert(Button::Key12, short_act(Action::NextLayer));
                        b
                    },
                },
            ],
        };

        let nomad = ProfileConfig {
            name: "Nomad Sculpt".to_string(),
            process_names: vec!["Nomad.exe".to_string(), "Nomad Sculpt".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: Some(38416),
            inherit_curve: true,
            inherit_axes: true,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "Sculpt".to_string(),
                lcd_cells: vec![
                    cell("Clay", "#FEBC90"),
                    cell("Move", "#ECCF68"),
                    cell("Smooth", "#4EA89B"),
                    cell("Crease", "#932B35"),
                    cell("Inflate", "#4EA89B"),
                    cell("Mask", "#ECCF68"),
                    cell("Sym", "#ECCF68"),
                    cell("Wire", "#FEBC90"),
                    cell("Voxel", "#932B35"),
                    cell("Solo", "#4EA89B"),
                    cell("Undo", "#FEBC90"),
                    cell("Redo", "#FEBC90"),
                ],
                bindings: {
                    let mut b = HashMap::new();
                    b.insert(Button::Key8, key_act("W"));
                    b.insert(Button::Key11, combo_act(&["Ctrl", "Z"]));
                    b.insert(Button::Key12, combo_act(&["Ctrl", "Y"]));
                    b.insert(Button::Fit, key_act("F"));
                    b
                },
            }],
        };

        let blender = ProfileConfig {
            name: "Blender".to_string(),
            process_names: vec!["blender.exe".to_string(), "Blender".to_string()],
            output_mode: OutputMode::Native3d,
            udp_port: None,
            inherit_curve: true,
            inherit_axes: true,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "Viewport".to_string(),
                lcd_cells: vec![
                    cell("Edit", "#FEBC90"),
                    cell("Wire", "#4EA89B"),
                    cell("X-Ray", "#932B35"),
                    cell("Grab", "#ECCF68"),
                    cell("Rotate", "#4EA89B"),
                    cell("Scale", "#ECCF68"),
                    cell("Local", "#FEBC90"),
                    cell("Cursor", "#932B35"),
                    cell("Overlay", "#4EA89B"),
                    cell("Undo", "#FEBC90"),
                    cell("Redo", "#FEBC90"),
                    cell("Render", "#932B35"),
                ],
                bindings: {
                    let mut b = HashMap::new();
                    b.insert(Button::Key1, key_act("Tab"));
                    b.insert(Button::Key2, combo_act(&["Shift", "Z"]));
                    b.insert(Button::Key3, combo_act(&["Alt", "Z"]));
                    b.insert(Button::Key4, key_act("G"));
                    b.insert(Button::Key5, key_act("R"));
                    b.insert(Button::Key6, key_act("S"));
                    b.insert(Button::Key7, key_act("NumpadDivide"));
                    b.insert(Button::Key8, combo_act(&["Shift", "C"]));
                    b.insert(Button::Key9, combo_act(&["Alt", "Shift", "Z"]));
                    b.insert(Button::Key10, combo_act(&["Ctrl", "Z"]));
                    b.insert(Button::Key11, combo_act(&["Ctrl", "Shift", "Z"]));
                    b.insert(Button::Key12, key_act("F12"));
                    bind_numpad_views(&mut b, "NumpadDot", true);
                    b
                },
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
            inherit_curve: true,
            inherit_axes: true,
            axis: AxisConfig::default(),
            layers: vec![LayerConfig {
                name: "3D Editor".to_string(),
                lcd_cells: vec![
                    cell("Select", "#ECCF68"),
                    cell("Move", "#4EA89B"),
                    cell("Rotate", "#FEBC90"),
                    cell("Scale", "#ECCF68"),
                    cell("Local", "#FEBC90"),
                    cell("Snap", "#4EA89B"),
                    cell("Run", "#4EA89B"),
                    cell("Scene", "#ECCF68"),
                    cell("Focus", "#ECCF68"),
                    cell("Undo", "#FEBC90"),
                    cell("Save", "#4EA89B"),
                    cell("Speed", "#ECCF68"),
                ],
                bindings: {
                    let mut b = HashMap::new();
                    b.insert(Button::Key1, key_act("Q"));
                    b.insert(Button::Key2, key_act("W"));
                    b.insert(Button::Key3, key_act("E"));
                    b.insert(Button::Key4, key_act("R"));
                    b.insert(Button::Key5, key_act("T"));
                    b.insert(Button::Key6, key_act("Y"));
                    b.insert(Button::Key7, key_act("F5"));
                    b.insert(Button::Key8, key_act("F6"));
                    b.insert(Button::Key9, key_act("F"));
                    b.insert(Button::Key10, combo_act(&["Ctrl", "Z"]));
                    b.insert(Button::Key11, combo_act(&["Ctrl", "S"]));
                    b.insert(Button::Key12, short_act(Action::CycleSpeed));
                    bind_numpad_views(&mut b, "F", false);
                    b
                },
            }],
        };

        Self {
            language: default_language(),
            lcd: LcdConfig::default(),
            screensaver: ScreensaverConfig::default(),
            long_press_ms: 450,
            udp_port: 38412,
            profiles: vec![global, plasticity, nomad, blender, godot],
        }
    }

    pub fn to_toml_string(&self) -> Result<String> {
        toml::to_string_pretty(self).context("failed to serialize config to TOML")
    }

    pub fn from_toml_str(s: &str) -> Result<Self> {
        let mut cfg: Self = toml::from_str(s).context("failed to parse TOML config")?;
        cfg.migrate_legacy_desktop();
        Ok(cfg)
    }

    pub fn global_profile_index(&self) -> usize {
        self.profiles
            .iter()
            .position(|p| p.process_names.is_empty())
            .unwrap_or(0)
    }

    pub fn global_profile(&self) -> &ProfileConfig {
        &self.profiles[self.global_profile_index()]
    }

    pub fn is_global_profile(&self, profile_idx: usize) -> bool {
        profile_idx == self.global_profile_index()
    }

    pub fn resolve_axis_config(&self, profile_idx: usize) -> AxisConfig {
        if self.profiles.is_empty() {
            return AxisConfig::default();
        }
        let p_idx = profile_idx.min(self.profiles.len() - 1);
        let p = &self.profiles[p_idx];
        if self.is_global_profile(p_idx) {
            return p.axis.clone();
        }
        let mut axis = p.axis.clone();
        let g = &self.global_profile().axis;
        if p.inherit_curve {
            axis.deadzone = g.deadzone;
            axis.curve = g.curve.clone();
        }
        if p.inherit_axes {
            axis.global_speed = g.global_speed;
            axis.sensitivity = g.sensitivity;
            axis.invert = g.invert;
            axis.dominant_axis = g.dominant_axis;
            axis.lock_rotation = g.lock_rotation;
            axis.lock_translation = g.lock_translation;
        }
        axis
    }

    pub fn resolve_binding(
        &self,
        profile_idx: usize,
        layer_idx: usize,
        global_overlay_layer: Option<usize>,
        button: Button,
    ) -> Option<ButtonBinding> {
        if self.profiles.is_empty() {
            return None;
        }
        let g_idx = self.global_profile_index();
        let g_prof = &self.profiles[g_idx];
        let g_l0 = g_prof.layers.first();

        if let Some(g_l) = global_overlay_layer {
            let target_idx = g_l.min(g_prof.layers.len().saturating_sub(1));
            let target = g_prof.layers.get(target_idx);
            if let Some(f_idx) = button.function_index() {
                if target_idx > 0
                    && target
                        .and_then(|l| l.lcd_cells.get(f_idx))
                        .is_some_and(|c| c.inherit_global)
                {
                    return g_l0.and_then(|l| l.bindings.get(&button).cloned());
                }
                if let Some(own) = target.and_then(|l| l.bindings.get(&button)) {
                    return Some(own.clone());
                }
                if target_idx > 0 {
                    if let Some(l0_bind) = g_l0.and_then(|l| l.bindings.get(&button)) {
                        if l0_bind.has_layer_switch() {
                            return Some(l0_bind.clone());
                        }
                    }
                }
                return None;
            }
            return target
                .and_then(|l| l.bindings.get(&button).cloned())
                .or_else(|| g_l0.and_then(|l| l.bindings.get(&button).cloned()));
        }

        let p_idx = profile_idx.min(self.profiles.len() - 1);
        let profile = &self.profiles[p_idx];
        let l_idx = layer_idx.min(profile.layers.len().saturating_sub(1));
        let layer = profile.layers.get(l_idx);

        if let Some(f_idx) = button.function_index() {
            if (!self.is_global_profile(p_idx) || l_idx > 0)
                && layer
                    .and_then(|l| l.lcd_cells.get(f_idx))
                    .is_some_and(|c| c.inherit_global)
            {
                return g_l0.and_then(|l| l.bindings.get(&button).cloned());
            }
            if let Some(own) = layer.and_then(|l| l.bindings.get(&button)) {
                return Some(own.clone());
            }
            if l_idx > 0 {
                if let Some(l0_bind) = profile.layers.first().and_then(|l| l.bindings.get(&button)) {
                    if l0_bind.has_layer_switch() {
                        return Some(l0_bind.clone());
                    }
                }
            }
            return None;
        }

        if let Some(b) = layer.and_then(|l| l.bindings.get(&button)) {
            return Some(b.clone());
        }
        if l_idx > 0 {
            if let Some(b) = profile.layers.first().and_then(|l| l.bindings.get(&button)) {
                return Some(b.clone());
            }
        }
        if !self.is_global_profile(p_idx) {
            if let Some(b) = g_l0.and_then(|l| l.bindings.get(&button)) {
                return Some(b.clone());
            }
        }
        None
    }

    pub fn resolve_lcd_cells(
        &self,
        profile_idx: usize,
        layer_idx: usize,
        global_overlay_layer: Option<usize>,
    ) -> [LcdCellConfig; 12] {
        if self.profiles.is_empty() {
            return std::array::from_fn(|_| LcdCellConfig::default());
        }
        let g_idx = self.global_profile_index();
        let (eff_p_idx, eff_l_idx) = if let Some(g_l) = global_overlay_layer {
            let g_prof = &self.profiles[g_idx];
            (g_idx, g_l.min(g_prof.layers.len().saturating_sub(1)))
        } else {
            let p_idx = profile_idx.min(self.profiles.len() - 1);
            let p = &self.profiles[p_idx];
            (p_idx, layer_idx.min(p.layers.len().saturating_sub(1)))
        };

        let on_global_l0 = self.is_global_profile(eff_p_idx) && eff_l_idx == 0;
        let active_layer = self.profiles[eff_p_idx].layers.get(eff_l_idx);
        let g_l0 = self.profiles[g_idx].layers.first();
        let p_l0 = self.profiles[eff_p_idx].layers.first();

        std::array::from_fn(|i| {
            let cell = active_layer.and_then(|l| l.lcd_cells.get(i));
            if !on_global_l0 && cell.is_some_and(|c| c.inherit_global) {
                return g_l0.and_then(|l| l.lcd_cells.get(i)).cloned().unwrap_or_default();
            }
            let btn = Button::ALL[i];
            if eff_l_idx > 0
                && cell.is_none_or(|c| c.label.is_empty() && c.icon.is_none())
                && !active_layer.is_some_and(|l| l.bindings.contains_key(&btn))
                && p_l0
                    .and_then(|l| l.bindings.get(&btn))
                    .is_some_and(ButtonBinding::has_layer_switch)
            {
                return p_l0.and_then(|l| l.lcd_cells.get(i)).cloned().unwrap_or_default();
            }
            cell.cloned().unwrap_or_default()
        })
    }

    /// One-time idempotent migration from legacy `"Desktop"` fallback profile to `"Global"`.
    pub fn migrate_legacy_desktop(&mut self) -> bool {
        if self.profiles.is_empty() {
            return false;
        }
        let g_idx = self.global_profile_index();
        if !self.profiles[g_idx].process_names.is_empty()
            || !self.profiles[g_idx].name.eq_ignore_ascii_case("desktop")
        {
            return false;
        }
        self.profiles[g_idx].name = "Global".to_string();
        let g_l0_bindings = self.profiles[g_idx]
            .layers
            .first()
            .map(|l| l.bindings.clone())
            .unwrap_or_default();
        let g_axis = self.profiles[g_idx].axis.clone();

        for (idx, p) in self.profiles.iter_mut().enumerate() {
            if idx == g_idx {
                continue;
            }
            for layer in &mut p.layers {
                layer.bindings.retain(|btn, bind| {
                    if btn.is_function_key() {
                        return true;
                    }
                    g_l0_bindings.get(btn) != Some(bind)
                });
            }
            if !p.inherit_curve
                && (p.axis.deadzone - g_axis.deadzone).abs() < 1e-5
                && p.axis.curve == g_axis.curve
            {
                p.inherit_curve = true;
            }
            if !p.inherit_axes
                && p.axis.sensitivity == g_axis.sensitivity
                && p.axis.invert == g_axis.invert
                && (p.axis.global_speed - g_axis.global_speed).abs() < 1e-5
                && p.axis.dominant_axis == g_axis.dominant_axis
                && p.axis.lock_rotation == g_axis.lock_rotation
                && p.axis.lock_translation == g_axis.lock_translation
            {
                p.inherit_axes = true;
            }
        }
        true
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
        assert_eq!(parsed.match_profile(Some("notepad.exe")).name, "Global");
        assert_eq!(parsed.match_profile(None).name, "Global");
    }

    #[test]
    fn test_legacy_desktop_migration_is_idempotent_and_preserves_overrides() {
        let legacy_toml = r#"
[[profiles]]
name = "Desktop"
process_names = []
output_mode = "emulate2d"

[profiles.axis]
deadzone = 0.04
global_speed = 1.0

[profiles.axis.curve]
type = "exponential"
power = 1.5

[[profiles.layers]]
name = "2D / System"

[profiles.layers.bindings.esc.short]
type = "key"
key = "Esc"

[profiles.layers.bindings.fit.short]
type = "key"
key = "Space"

[profiles.layers.bindings.key1.short]
type = "combo"
keys = ["Ctrl", "C"]

[[profiles]]
name = "Plasticity"
process_names = ["Plasticity.exe"]
output_mode = "native3d"

[profiles.axis]
deadzone = 0.04
global_speed = 1.4

[profiles.axis.curve]
type = "exponential"
power = 1.5

[[profiles.layers]]
name = "Modeling"

[profiles.layers.bindings.esc.short]
type = "key"
key = "Esc"

[profiles.layers.bindings.fit.short]
type = "key"
key = "/"

[profiles.layers.bindings.key1.short]
type = "key"
key = "E"
"#;
        let parsed = AppConfig::from_toml_str(legacy_toml).unwrap();
        assert_eq!(parsed.profiles[0].name, "Global");
        let plast = &parsed.profiles[1];
        assert!(plast.inherit_curve);
        assert!(!plast.inherit_axes, "different global_speed must not inherit_axes");
        assert!(!plast.layers[0].bindings.contains_key(&Button::Esc));
        assert_eq!(
            plast.layers[0].bindings.get(&Button::Fit).and_then(|b| b.short.as_ref()),
            Some(&Action::Key { key: "/".to_string() })
        );
        assert_eq!(
            plast.layers[0].bindings.get(&Button::Key1).and_then(|b| b.short.as_ref()),
            Some(&Action::Key { key: "E".to_string() })
        );

        let toml2 = parsed.to_toml_string().unwrap();
        let parsed2 = AppConfig::from_toml_str(&toml2).unwrap();
        assert_eq!(parsed2, parsed);
    }

    #[test]
    fn test_resolve_binding_cells_axis_and_overlay() {
        let mut cfg = AppConfig::default_starter();
        // Add Layer 2 to Global
        cfg.profiles[0].layers.push(LayerConfig {
            name: "OBS / Media".to_string(),
            lcd_cells: vec![cell("Scene 1", "#ECCF68"); 12],
            bindings: {
                let mut b = HashMap::new();
                b.insert(Button::Key1, key_act("F13"));
                b
            },
        });
        // Plasticity Key11 inherits from Global
        cfg.profiles[1].layers[0].lcd_cells[10].inherit_global = true;
        // Plasticity Layer 0 disables Tab locally
        cfg.profiles[1].layers[0].bindings.insert(
            Button::Tab,
            ButtonBinding {
                short: Some(Action::None),
                long: None,
            },
        );
        // Plasticity inherits curve from Global, customizes axes speed
        cfg.profiles[0].axis.deadzone = 0.09;
        cfg.profiles[1].inherit_curve = true;
        cfg.profiles[1].inherit_axes = false;
        cfg.profiles[1].axis.global_speed = 1.75;

        // 19 base keys inherit Global -> Layer 0 -> Layer 1
        assert_eq!(
            cfg.resolve_binding(1, 1, None, Button::Esc).and_then(|b| b.short),
            Some(Action::Key { key: "Esc".to_string() })
        );
        assert_eq!(
            cfg.resolve_binding(1, 1, None, Button::Fit).and_then(|b| b.short),
            Some(Action::Key { key: "/".to_string() })
        );
        // Explicit local disable stops inheritance
        assert_eq!(
            cfg.resolve_binding(1, 0, None, Button::Tab).and_then(|b| b.short),
            Some(Action::None)
        );
        // Key1..12: Key1 is local ("E"), Key11 inherits Global ("LED" / ToggleLed)
        assert_eq!(
            cfg.resolve_binding(1, 0, None, Button::Key1).and_then(|b| b.short),
            Some(Action::Key { key: "E".to_string() })
        );
        assert_eq!(
            cfg.resolve_binding(1, 0, None, Button::Key11).and_then(|b| b.short),
            Some(Action::ToggleLed)
        );
        let cells = cfg.resolve_lcd_cells(1, 0, None);
        assert_eq!(cells[10].label, "LED");

        // Global overlay layer (Global Layer 2)
        assert_eq!(
            cfg.resolve_binding(1, 0, Some(1), Button::Key1).and_then(|b| b.short),
            Some(Action::Key { key: "F13".to_string() })
        );
        assert_eq!(
            cfg.resolve_binding(1, 0, Some(1), Button::Esc).and_then(|b| b.short),
            Some(Action::Key { key: "Esc".to_string() })
        );
        let ov_cells = cfg.resolve_lcd_cells(1, 0, Some(1));
        assert_eq!(ov_cells[0].label, "Scene 1");

        // Split 6DoF inheritance
        let eff_axis = cfg.resolve_axis_config(1);
        assert!((eff_axis.deadzone - 0.09).abs() < 1e-6);
        assert!((eff_axis.global_speed - 1.75).abs() < 1e-6);
    }

    #[test]
    fn test_toggle_global_layer_toml_roundtrip() {
        let mut cfg = AppConfig::default_starter();
        cfg.profiles[0].layers[0].bindings.insert(
            Button::V3,
            ButtonBinding {
                short: Some(Action::ToggleGlobalLayer { index: 1 }),
                long: None,
            },
        );
        let toml_text = cfg.to_toml_string().unwrap();
        let parsed = AppConfig::from_toml_str(&toml_text).unwrap();
        assert_eq!(
            parsed.profiles[0].layers[0].bindings.get(&Button::V3),
            cfg.profiles[0].layers[0].bindings.get(&Button::V3)
        );
    }

    #[test]
    fn test_toml_custom_curve_and_language_roundtrip() {
        let mut cfg = AppConfig::default_starter();
        cfg.language = "en".to_string();
        cfg.profiles[0].axis.curve = crate::pipeline::ResponseCurve::Custom {
            points: vec![[0.25, 0.1], [0.7, 0.85]],
        };
        let toml_text = cfg.to_toml_string().unwrap();
        let parsed = AppConfig::from_toml_str(&toml_text).unwrap();
        assert_eq!(parsed.language, "en");
        assert_eq!(parsed.profiles[0].axis.curve, cfg.profiles[0].axis.curve);

        // Missing language defaults to "ru"
        let stripped = toml_text.replacen("language = \"en\"\n", "", 1);
        let fallback = AppConfig::from_toml_str(&stripped).unwrap();
        assert_eq!(fallback.language, "ru");
    }

    #[test]
    fn test_toml_lcd_mode_actions_and_media_fps_roundtrip() {
        let mut cfg = AppConfig::default_starter();
        cfg.lcd.media_fps = 5;
        cfg.profiles[0].layers[0].bindings.insert(
            Button::V1,
            ButtonBinding {
                short: Some(Action::ToggleLcdMode {
                    mode: LcdMode::Media,
                }),
                long: Some(Action::CycleLcdMode),
            },
        );
        let toml_text = cfg.to_toml_string().unwrap();
        let parsed = AppConfig::from_toml_str(&toml_text).unwrap();
        assert_eq!(parsed.lcd.media_fps, 5);
        assert_eq!(
            parsed.profiles[0].layers[0].bindings.get(&Button::V1),
            cfg.profiles[0].layers[0].bindings.get(&Button::V1)
        );
    }

    #[test]
    fn test_legacy_status_position_aliases() {
        let mut cfg = AppConfig::default_starter();
        cfg.lcd.status_position = LcdStatusPosition::TopCenter;
        let toml_text = cfg.to_toml_string().unwrap();

        let legacy_left = toml_text.replacen("status_position = \"top_center\"", "status_position = \"bottom_left\"", 1);
        let parsed_left = AppConfig::from_toml_str(&legacy_left).unwrap();
        assert_eq!(parsed_left.lcd.status_position, LcdStatusPosition::Top);

        let legacy_center = toml_text.replacen("status_position = \"top_center\"", "status_position = \"bottom_center\"", 1);
        let parsed_center = AppConfig::from_toml_str(&legacy_center).unwrap();
        assert_eq!(parsed_center.lcd.status_position, LcdStatusPosition::TopCenter);
    }

    #[test]
    fn test_function_key_layer_switch_inherits_from_layer0_unless_overridden() {
        let mut cfg = AppConfig::default_starter();
        let layer2 = LayerConfig {
            name: "Layer 2".to_string(),
            ..Default::default()
        };
        cfg.profiles[0].layers.push(layer2);

        // 1. Empty Layer 2 inherits Key12 = NextLayer and "Layer" LCD cell from Layer 0
        assert_eq!(
            cfg.resolve_binding(0, 1, None, Button::Key12).and_then(|b| b.short),
            Some(Action::NextLayer)
        );
        let cells_l2 = cfg.resolve_lcd_cells(0, 1, None);
        assert_eq!(cells_l2[11].label, "Layer");

        // 2. Non-layer-switch Key1 = Copy on Layer 0 does NOT leak to Layer 2 when inherit_global == false
        assert!(cfg.resolve_binding(0, 1, None, Button::Key1).is_none());

        // 3. Explicit Action::None on Layer 2 stops the Layer 0 fallback
        cfg.profiles[0].layers[1].bindings.insert(
            Button::Key12,
            ButtonBinding {
                short: Some(Action::None),
                long: None,
            },
        );
        assert_eq!(
            cfg.resolve_binding(0, 1, None, Button::Key12).and_then(|b| b.short),
            Some(Action::None)
        );
        let cells_l2_off = cfg.resolve_lcd_cells(0, 1, None);
        assert!(cells_l2_off[11].label.is_empty());
    }
}
