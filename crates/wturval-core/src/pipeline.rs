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
        let mut norm = [0.0f32; 6];

        for i in 0..6 {
            let centered = (raw[i] as f32) - (self.zero_offset[i] as f32);
            norm[i] = (centered / range).clamp(-1.0, 1.0);
        }

        if cfg.lock_translation {
            norm[0..3].fill(0.0);
        }
        if cfg.lock_rotation {
            norm[3..6].fill(0.0);
        }
        if cfg.dominant_axis {
            let mut max_idx = 0usize;
            let mut max_abs = 0.0f32;
            for (i, &val) in norm.iter().enumerate() {
                let a = (val * cfg.sensitivity[i]).abs();
                if a > max_abs {
                    max_abs = a;
                    max_idx = i;
                }
            }
            if max_abs > 0.0 {
                let winner = norm[max_idx];
                norm = [0.0; 6];
                norm[max_idx] = winner;
            } else {
                norm = [0.0; 6];
            }
        }

        let curve_3d = |v: [f32; 3]| -> [f32; 3] {
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if !len.is_finite() || len <= dz {
                return [0.0; 3];
            }
            // Smoothly remap radial magnitude [deadzone, 1.0] -> [0.0, 1.0] without distorting direction.
            let rescaled = ((len - dz) / (1.0 - dz)).clamp(0.0, 1.0);
            let curved = match cfg.curve {
                ResponseCurve::Linear => rescaled,
                ResponseCurve::Exponential { power } => rescaled.powf(power.max(0.1)),
            };
            let gain = curved / len;
            [v[0] * gain, v[1] * gain, v[2] * gain]
        };
        let t = curve_3d([norm[0], norm[1], norm[2]]);
        let r = curve_3d([norm[3], norm[4], norm[5]]);
        let curved6 = [t[0], t[1], t[2], r[0], r[1], r[2]];

        let mut out = [0.0f32; 6];
        for i in 0..6 {
            let signed = curved6[i] * cfg.sensitivity[i] * speed;
            out[i] = if cfg.invert[i] { -signed } else { signed };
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

        // Single-axis full deflection -> 1.0
        let single = pipe.process([350, 0, 0, 0, -350, 0], &cfg, 350);
        assert!((single.tx - 1.0).abs() < 1e-5);
        assert!((single.ry + 1.0).abs() < 1e-5);

        // Full 45° diagonal stays on the unit sphere (no √2 corner boost)
        let diag = pipe.process([350, -350, 0, 0, 0, 0], &cfg, 350);
        assert!((diag.tx.hypot(diag.ty) - 1.0).abs() < 1e-5);
        assert!((diag.tx - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        assert!((diag.ty + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);

        // Cross-axis notch check: ty alone is below deadzone, but 3D norm exceeds it
        let off_axis = pipe.process([200, 10, 0, 0, 0, 0], &cfg, 350);
        assert!(off_axis.ty > 0.0);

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
        let v = pipe.process([175, 0, 0, 0, -175, 0], &cfg, 350);
        assert!((v.tx + 0.25).abs() < 1e-5);
        assert!((v.ry + 0.125).abs() < 1e-5);
    }

    #[test]
    fn test_isotropic_3d_angle_preservation() {
        let pipe = AxisPipeline::new();
        let cfg = AxisConfig {
            deadzone: 0.04,
            curve: ResponseCurve::Exponential { power: 2.0 },
            ..Default::default()
        };

        // T = (0.6, 0.2, 0) ratio 3:1; R = (0, -0.3, 0.6) ratio -1:2
        let v = pipe.process([210, 70, 0, 0, -105, 210], &cfg, 350);
        assert!((v.tx / v.ty - 3.0).abs() < 1e-5);
        assert!((v.rz / v.ry + 2.0).abs() < 1e-5);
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
