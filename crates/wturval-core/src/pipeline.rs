use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AxisValues {
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub rx: f32,
    pub ry: f32,
    pub rz: f32,
}

impl AxisValues {
    pub fn as_array(self) -> [f32; 6] {
        [self.tx, self.ty, self.tz, self.rx, self.ry, self.rz]
    }

    pub fn from_array(v: [f32; 6]) -> Self {
        Self {
            tx: v[0],
            ty: v[1],
            tz: v[2],
            rx: v[3],
            ry: v[4],
            rz: v[5],
        }
    }

    pub fn is_zero(self) -> bool {
        self.as_array().iter().all(|&v| v == 0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponseCurve {
    Linear,
    Exponential { power: f32 },
}

impl Default for ResponseCurve {
    fn default() -> Self {
        Self::Exponential { power: 1.5 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisConfig {
    pub deadzone: f32,
    pub curve: ResponseCurve,
    pub sensitivity: [f32; 6],
    pub invert: [bool; 6],
    pub global_speed: f32,
    pub dominant_axis: bool,
    pub lock_rotation: bool,
    pub lock_translation: bool,
}

impl Default for AxisConfig {
    fn default() -> Self {
        Self {
            deadzone: 0.04,
            curve: ResponseCurve::default(),
            sensitivity: [1.0; 6],
            invert: [false; 6],
            global_speed: 1.0,
            dominant_axis: false,
            lock_rotation: false,
            lock_translation: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AxisPipeline {
    zero_offset: [i16; 6],
}

impl AxisPipeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn calibrate(&mut self, raw: [i16; 6]) {
        self.zero_offset = raw;
    }

    pub fn zero_offset(&self) -> [i16; 6] {
        self.zero_offset
    }

    pub fn process(&self, raw: [i16; 6], cfg: &AxisConfig, axis_range: i16) -> AxisValues {
        let range = (axis_range.max(1)) as f32;
        let dz = cfg.deadzone.clamp(0.0, 0.9);
        let speed = cfg.global_speed.max(0.0);
        let mut out = [0.0f32; 6];

        for i in 0..6 {
            let centered = (raw[i] as f32) - (self.zero_offset[i] as f32);
            let norm = (centered / range).clamp(-1.0, 1.0);
            let abs_v = norm.abs();
            if abs_v <= dz {
                continue;
            }

            // Smoothly remap [deadzone, 1.0] -> [0.0, 1.0] so there is no step jump at the threshold.
            let rescaled = ((abs_v - dz) / (1.0 - dz)).clamp(0.0, 1.0);
            let curved = match cfg.curve {
                ResponseCurve::Linear => rescaled,
                ResponseCurve::Exponential { power } => rescaled.powf(power.max(0.1)),
            };

            let signed = norm.signum() * curved * cfg.sensitivity[i] * speed;
            out[i] = if cfg.invert[i] { -signed } else { signed };
        }

        if cfg.lock_translation {
            out[0] = 0.0;
            out[1] = 0.0;
            out[2] = 0.0;
        }
        if cfg.lock_rotation {
            out[3] = 0.0;
            out[4] = 0.0;
            out[5] = 0.0;
        }
        if cfg.dominant_axis {
            let mut max_idx = 0usize;
            let mut max_abs = 0.0f32;
            for (i, &val) in out.iter().enumerate() {
                let a = val.abs();
                if a > max_abs {
                    max_abs = a;
                    max_idx = i;
                }
            }
            if max_abs > 0.0 {
                let winner = out[max_idx];
                out = [0.0; 6];
                out[max_idx] = winner;
            }
        }

        AxisValues::from_array(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deadzone_and_smooth_remap() {
        let pipe = AxisPipeline::new();
        let cfg = AxisConfig {
            deadzone: 0.1,
            curve: ResponseCurve::Linear,
            ..Default::default()
        };

        // Inside deadzone (35 / 350 = 0.10) -> 0
        let at_edge = pipe.process([35, 0, 0, 0, 0, 0], &cfg, 350);
        assert_eq!(at_edge.tx, 0.0);

        // Full deflection -> 1.0
        let full = pipe.process([350, -350, 0, 0, 0, 0], &cfg, 350);
        assert!((full.tx - 1.0).abs() < 1e-5);
        assert!((full.ty + 1.0).abs() < 1e-5);

        // Midpoint past deadzone: norm = 0.55 => (0.55 - 0.1) / 0.9 = 0.5
        let mid = pipe.process([192, 0, 0, 0, 0, 0], &cfg, 350);
        assert!(mid.tx > 0.49 && mid.tx < 0.51);
    }

    #[test]
    fn test_exponential_curve_and_invert() {
        let pipe = AxisPipeline::new();
        let cfg = AxisConfig {
            deadzone: 0.0,
            curve: ResponseCurve::Exponential { power: 2.0 },
            sensitivity: [2.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            invert: [true, false, false, false, false, false],
            global_speed: 0.5,
            ..Default::default()
        };

        // 0.5^2 = 0.25; * sens(2.0) * speed(0.5) = 0.25; inverted => -0.25
        let v = pipe.process([175, -175, 0, 0, 0, 0], &cfg, 350);
        assert!((v.tx + 0.25).abs() < 1e-5);
        assert!((v.ty + 0.125).abs() < 1e-5);
    }

    #[test]
    fn test_locks_dominant_and_calibration() {
        let mut pipe = AxisPipeline::new();
        pipe.calibrate([10, -10, 0, 0, 0, 0]);

        let cfg_rot_lock = AxisConfig {
            deadzone: 0.0,
            curve: ResponseCurve::Linear,
            lock_rotation: true,
            ..Default::default()
        };
        let v = pipe.process([10, -10, 350, 200, 100, 50], &cfg_rot_lock, 350);
        assert_eq!(v.tx, 0.0);
        assert_eq!(v.ty, 0.0);
        assert!((v.tz - 1.0).abs() < 1e-5);
        assert_eq!(v.rx, 0.0);
        assert_eq!(v.ry, 0.0);
        assert_eq!(v.rz, 0.0);

        let cfg_dom = AxisConfig {
            deadzone: 0.0,
            curve: ResponseCurve::Linear,
            dominant_axis: true,
            ..Default::default()
        };
        let d = pipe.process([110, -10, 50, -300, 100, 0], &cfg_dom, 350);
        assert_eq!(d.tx, 0.0);
        assert_eq!(d.tz, 0.0);
        assert!((d.rx + (300.0 / 350.0)).abs() < 1e-5);

        let cfg_trans_lock = AxisConfig {
            deadzone: 0.0,
            curve: ResponseCurve::Linear,
            lock_translation: true,
            ..Default::default()
        };
        let tl = pipe.process([300, 200, 100, 175, 0, 0], &cfg_trans_lock, 350);
        assert_eq!(tl.tx, 0.0);
        assert_eq!(tl.ty, 0.0);
        assert_eq!(tl.tz, 0.0);
        assert!((tl.rx - 0.5).abs() < 1e-5);
    }
}
