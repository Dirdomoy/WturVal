use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use anyhow::{Context, Result};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

use crate::config::{LayerConfig, LcdCellConfig, LcdConfig, LcdStatusPosition, LcdTheme, ProfileConfig};
use crate::lcd::{scale_rgb_to_bgr565, LCD_HEIGHT, LCD_WIDTH};

#[derive(Debug, Clone)]
pub struct HudStatus {
    pub profile_name: String,
    pub layer_name: String,
    pub layer_index: usize,
    pub layer_count: usize,
    pub lock_rotation: bool,
    pub lock_translation: bool,
    pub dominant_axis: bool,
    pub speed_label: String,
    pub led_on: bool,
}

#[derive(Debug, Clone)]
pub struct CellView {
    pub key_num: u8,
    pub label: String,
    pub accent_rgb: [u8; 3],
    pub active: bool,
    pub icon_path: Option<String>,
    pub icon_bg: bool,
}

pub fn parse_hex_rgb(hex: Option<&str>, fallback: [u8; 3]) -> [u8; 3] {
    let Some(s) = hex else {
        return fallback;
    };
    let clean = s.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&clean[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&clean[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&clean[4..6], 16) else {
        return fallback;
    };
    [r, g, b]
}

pub fn cells_from_slice(cells: &[LcdCellConfig]) -> [CellView; 12] {
    std::array::from_fn(|i| {
        let cfg = cells.get(i);
        CellView {
            key_num: (i + 1) as u8,
            label: cfg.map(|c| c.label.clone()).unwrap_or_default(),
            accent_rgb: parse_hex_rgb(cfg.and_then(|c| c.accent.as_deref()), [59, 130, 246]),
            active: false,
            icon_path: cfg.and_then(|c| c.icon.clone()).filter(|s| !s.trim().is_empty()),
            icon_bg: cfg.is_some_and(|c| c.icon_bg),
        }
    })
}

pub fn cells_from_layer(layer: &LayerConfig) -> [CellView; 12] {
    cells_from_slice(&layer.lcd_cells)
}

pub fn hud_status_from_profile(
    profile: &ProfileConfig,
    layer_idx: usize,
    led_on: bool,
) -> HudStatus {
    let count = profile.layers.len().max(1);
    let idx = layer_idx.min(count - 1);
    let layer_name = profile
        .layers
        .get(idx)
        .map(|l| l.name.clone())
        .unwrap_or_else(|| "Default".to_string());
    HudStatus {
        profile_name: profile.name.clone(),
        layer_name,
        layer_index: idx,
        layer_count: count,
        lock_rotation: profile.axis.lock_rotation,
        lock_translation: profile.axis.lock_translation,
        dominant_axis: profile.axis.dominant_axis,
        speed_label: format!("{:.1}x", profile.axis.global_speed),
        led_on,
    }
}

fn load_system_font_bytes() -> Option<Vec<u8>> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\tahoma.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ]
    };

    for path_str in candidates {
        let p = Path::new(path_str);
        if p.exists() {
            if let Ok(bytes) = fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}

fn load_system_bold_font_bytes() -> Option<&'static [u8]> {
    static BOLD_FONT: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    BOLD_FONT
        .get_or_init(|| {
            let candidates: &[&str] = if cfg!(windows) {
                &[
                    r"C:\Windows\Fonts\segoeuib.ttf",
                    r"C:\Windows\Fonts\arialbd.ttf",
                    r"C:\Windows\Fonts\tahomabd.ttf",
                ]
            } else if cfg!(target_os = "macos") {
                &[
                    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                    "/System/Library/Fonts/Helvetica.ttc",
                ]
            } else {
                &[
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
                ]
            };
            for path_str in candidates {
                let p = Path::new(path_str);
                if p.exists() {
                    if let Ok(bytes) = fs::read(p) {
                        return Some(bytes);
                    }
                }
            }
            None
        })
        .as_deref()
}

fn fill_rounded_rect_aa(
    pixmap: &mut Pixmap,
    rect: [f32; 4],
    r: f32,
    color: Color,
    anti_alias: bool,
) {
    let [x, y, w, h] = rect;
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();

    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = anti_alias;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_rounded_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    fill_rounded_rect_aa(pixmap, [x, y, w, h], r, color, true);
}

fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(color);
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn blend_pixel(pixmap: &mut Pixmap, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    if x < 0 || y < 0 || x >= w || y >= h || alpha <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    let data = pixmap.data_mut();
    for c in 0..3 {
        let bg = data[idx + c] as f32;
        let fg = rgb[c] as f32;
        data[idx + c] = (bg * (1.0 - a) + fg * a).round().clamp(0.0, 255.0) as u8;
    }
    data[idx + 3] = 255;
}

fn fit_text_to_width(font: Option<&FontRef<'_>>, text: &str, px: f32, max_w: f32) -> String {
    if measure_text_width(font, text, px) <= max_w {
        return text.to_string();
    }
    if max_w < px * 0.6 {
        return String::new();
    }
    let mut s: String = text.chars().collect();
    while !s.is_empty() {
        s.pop();
        let candidate = if s.is_empty() {
            "…".to_string()
        } else {
            format!("{s}…")
        };
        if measure_text_width(font, &candidate, px) <= max_w {
            return candidate;
        }
    }
    String::new()
}

fn compute_status_title_layout(
    font: Option<&FontRef<'_>>,
    title: &str,
    px: f32,
    pos: LcdStatusPosition,
    badges_left_x: f32,
) -> (String, f32) {
    let max_right = (badges_left_x - 8.0).max(10.0);
    let avail_w = (max_right - 10.0).max(0.0);
    let fitted = fit_text_to_width(font, title, px, avail_w);
    let w = measure_text_width(font, &fitted, px);
    let x = match pos {
        LcdStatusPosition::Top => 10.0,
        LcdStatusPosition::TopCenter => (((LCD_WIDTH as f32) - w) * 0.5)
            .min(max_right - w)
            .max(10.0),
    };
    (fitted, x)
}

fn measure_text_width(font: Option<&FontRef<'_>>, text: &str, px: f32) -> f32 {
    if let Some(f) = font {
        let scaled = f.as_scaled(PxScale::from(px));
        text.chars().map(|ch| scaled.h_advance(f.glyph_id(ch))).sum()
    } else {
        (text.chars().count() as f32) * (px * 0.62)
    }
}

fn draw_text(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    text: &str,
    x: f32,
    baseline_y: f32,
    px: f32,
    rgb: [u8; 3],
) {
    draw_text_mode(pixmap, font, text, [x, baseline_y], px, rgb, None);
}

fn draw_text_crisp(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    text: &str,
    x: f32,
    baseline_y: f32,
    px: f32,
    rgb: [u8; 3],
) {
    draw_text_mode(pixmap, font, text, [x, baseline_y], px, rgb, Some(0.45));
}

fn draw_text_mode(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    text: &str,
    pos: [f32; 2],
    px: f32,
    rgb: [u8; 3],
    crisp_threshold: Option<f32>,
) {
    let [x, baseline_y] = pos;
    let Some(f) = font else {
        // Minimal 3x5 / 5x7 fallback block marker if no system TTF exists.
        let step = (px * 0.55).max(4.0);
        for (i, ch) in text.chars().enumerate() {
            if !ch.is_whitespace() {
                let cx = x + (i as f32) * step;
                let cy = baseline_y - px * 0.7;
                fill_rect(
                    pixmap,
                    cx,
                    cy,
                    (step * 0.7).max(2.0),
                    (px * 0.65).max(3.0),
                    Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255),
                );
            }
        }
        return;
    };

    let scaled = f.as_scaled(PxScale::from(px));
    let mut cursor_x = x;
    let mut prev_glyph = None;

    for ch in text.chars() {
        let id = f.glyph_id(ch);
        if let Some(prev) = prev_glyph {
            cursor_x += scaled.kern(prev, id);
        }
        let glyph = id.with_scale_and_position(PxScale::from(px), ab_glyph::point(cursor_x, baseline_y));
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let ox = bounds.min.x.floor() as i32;
            let oy = bounds.min.y.floor() as i32;
            outlined.draw(|gx, gy, cov| {
                if let Some(th) = crisp_threshold {
                    if cov >= th {
                        blend_pixel(pixmap, ox + (gx as i32), oy + (gy as i32), rgb, 1.0);
                    }
                } else {
                    blend_pixel(pixmap, ox + (gx as i32), oy + (gy as i32), rgb, cov);
                }
            });
        }
        cursor_x += scaled.h_advance(id);
        prev_glyph = Some(id);
    }
}

fn draw_badge(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    right_x: f32,
    y: f32,
    text: &str,
    bg: Color,
    fg: [u8; 3],
) -> f32 {
    draw_badge_mode(pixmap, font, [right_x, y], text, bg, fg, false)
}

fn draw_badge_crisp(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    right_x: f32,
    y: f32,
    text: &str,
    bg: Color,
    fg: [u8; 3],
) -> f32 {
    draw_badge_mode(pixmap, font, [right_x, y], text, bg, fg, true)
}

fn draw_badge_mode(
    pixmap: &mut Pixmap,
    font: Option<&FontRef<'_>>,
    anchor: [f32; 2],
    text: &str,
    bg: Color,
    fg: [u8; 3],
    crisp: bool,
) -> f32 {
    let [right_x, y] = anchor;
    let text_w = measure_text_width(font, text, 12.0);
    let w = text_w + 12.0;
    let x = right_x - w;
    fill_rounded_rect_aa(pixmap, [x, y, w, 18.0], 4.0, bg, !crisp);
    draw_text_mode(
        pixmap,
        font,
        text,
        [x + 6.0, y + 13.0],
        12.0,
        fg,
        if crisp { Some(0.45) } else { None },
    );
    x - 5.0
}

fn load_cell_icon_pixmap(path: &str, target_px: u32) -> Option<Arc<Pixmap>> {
    type IconCache = Mutex<HashMap<(String, u32, u64), Option<Arc<Pixmap>>>>;
    static CACHE: OnceLock<IconCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let mtime = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = (path.to_string(), target_px, mtime);
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }

    let rendered = decode_icon_pixmap(path, target_px).map(Arc::new);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(key, rendered.clone());
    }
    rendered
}

fn decode_icon_pixmap(path: &str, target_px: u32) -> Option<Pixmap> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut out = Pixmap::new(target_px, target_px)?;
    let is_svg = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    if is_svg {
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).ok()?;
        let sz = tree.size();
        if sz.width() <= 0.0 || sz.height() <= 0.0 {
            return None;
        }
        let scale = (target_px as f32 / sz.width()).min(target_px as f32 / sz.height());
        let tx = (target_px as f32 - sz.width() * scale) * 0.5;
        let ty = (target_px as f32 - sz.height() * scale) * 0.5;
        let transform = Transform::from_scale(scale, scale).post_translate(tx, ty);
        resvg::render(&tree, transform, &mut out.as_mut());
        return Some(out);
    }

    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img.resize(target_px, target_px, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    let ox = ((target_px - rw) / 2) as usize;
    let oy = ((target_px - rh) / 2) as usize;
    let dst = out.data_mut();
    for y in 0..rh as usize {
        for x in 0..rw as usize {
            let p = rgba.get_pixel(x as u32, y as u32).0;
            let a = p[3] as u16;
            let di = ((oy + y) * (target_px as usize) + (ox + x)) * 4;
            // tiny-skia expects premultiplied RGBA
            dst[di] = ((p[0] as u16 * a + 127) / 255) as u8;
            dst[di + 1] = ((p[1] as u16 * a + 127) / 255) as u8;
            dst[di + 2] = ((p[2] as u16 * a + 127) / 255) as u8;
            dst[di + 3] = p[3];
        }
    }
    Some(out)
}

fn draw_icon_pixmap(pixmap: &mut Pixmap, icon: &Pixmap, x: f32, y: f32) {
    pixmap.draw_pixmap(
        x.round() as i32,
        y.round() as i32,
        icon.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn fill_circle_crisp(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = false;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Draws a solid `#0C0704` capsule plaque with a 2x2 pixel-stipple outer halo (`halo_px`)
/// so LZ77 compresses cell backgrounds cleanly without multi-shade wave bleed-through.
fn draw_pixel_capsule_halo(pixmap: &mut Pixmap, rect: [f32; 4], r: f32, halo_px: f32) {
    let [x, y, w, h] = rect;
    let x0 = ((x - halo_px).floor() as i32).max(0);
    let y0 = ((y - halo_px).floor() as i32).max(0);
    let x1 = ((x + w + halo_px).ceil() as i32).min(LCD_WIDTH as i32);
    let y1 = ((y + h + halo_px).ceil() as i32).min(LCD_HEIGHT as i32);

    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let hx = (w * 0.5 - r).max(0.0);
    let hy = (h * 0.5 - r).max(0.0);
    let data = pixmap.data_mut();

    for py in y0..y1 {
        let fy = (py as f32 + 0.5 - cy).abs() - hy;
        let qy = fy.max(0.0);
        let row_off = (py as usize) * LCD_WIDTH;
        for px in x0..x1 {
            let fx = (px as f32 + 0.5 - cx).abs() - hx;
            let qx = fx.max(0.0);
            let outside = (qx * qx + qy * qy).sqrt();
            let inside = fx.max(fy).min(0.0);
            let sdf = outside + inside - r;
            if sdf <= 0.0 || (sdf <= halo_px && (((px >> 1) + (py >> 1)) & 1) == 0) {
                let idx = (row_off + (px as usize)) * 4;
                data[idx] = 12;
                data[idx + 1] = 7;
                data[idx + 2] = 4;
                data[idx + 3] = 255;
            }
        }
    }
}

/// Renders 3-layer trochoidal/Gerstner parallax waves with horizontal engraving hatches
/// on a 320x75 logical grid (2x2 blocks on 640x150) over `#0C0704`.
fn draw_admiralty_waves(pixmap: &mut Pixmap, wave_phase: f32) {
    struct WaveLayer {
        base_y: f32,
        amp: f32,
        freq: f32,
        speed: f32,
        phase_off: f32,
        crest: [u8; 3],
        body: [u8; 3],
        fade: f32,
    }

    let gw = LCD_WIDTH / 2; // 320
    let gh = LCD_HEIGHT / 2; // 75
    let gh_f = gh as f32;
    let freq_scale = 200.0 / (gw as f32);

    let layers = [
        WaveLayer {
            base_y: gh_f * 0.32,
            amp: gh_f * 0.085,
            freq: 0.055 * freq_scale,
            speed: 0.45,
            phase_off: 0.0,
            crest: [148, 118, 62],
            body: [92, 63, 42],
            fade: gh_f * 0.24,
        },
        WaveLayer {
            base_y: gh_f * 0.49,
            amp: gh_f * 0.105,
            freq: 0.072 * freq_scale,
            speed: 0.72,
            phase_off: 2.1,
            crest: [72, 148, 136],
            body: [128, 86, 56],
            fade: gh_f * 0.26,
        },
        WaveLayer {
            base_y: gh_f * 0.65,
            amp: gh_f * 0.095,
            freq: 0.088 * freq_scale,
            speed: 1.02,
            phase_off: 4.3,
            crest: [186, 158, 82],
            body: [104, 70, 46],
            fade: gh_f * 0.22,
        },
    ];

    // Background #0C0704 blended with lifted opacity (220/256) so warm brown
    // hatching stays clearly visible on the TN panel at soft_brightness = 0.5.
    const BG: [i32; 3] = [12, 7, 4];
    const OP: i32 = 220;
    const INV_OP: i32 = 256 - OP;

    let max_y = (gh_f * 0.90).floor() as usize;
    let mut grid = vec![[12u8, 7u8, 4u8]; gw * gh];

    for layer in &layers {
        let mv = wave_phase * layer.speed;
        for x in 0..gw {
            let ph = (x as f32) * layer.freq - mv + layer.phase_off;
            let profile = ph.sin()
                + 0.32 * (2.0 * ph - 0.6).sin()
                + 0.16 * (ph * 0.52 + 1.3).sin();
            let crest_y = layer.base_y - layer.amp * profile;
            let y_start = (crest_y.floor() as i32).max(0) as usize;
            let y_end = ((crest_y + layer.fade).ceil() as usize).min(max_y);
            for y in y_start..y_end {
                let dy = (y as f32) - crest_y;
                if dy < 0.0 {
                    continue;
                }
                let idx = y * gw + x;
                if dy < 1.35 {
                    grid[idx] = layer.crest;
                } else {
                    let t = 1.0 - dy / layer.fade;
                    let draw = if t > 0.66 {
                        true
                    } else if t > 0.38 {
                        y % 2 == 0
                    } else if t > 0.15 {
                        y % 3 == 0
                    } else {
                        y % 4 == 0
                    };
                    if draw {
                        let boost = if dy < 3.2 { 1.18f32 } else { 1.0f32 };
                        grid[idx] = [
                            ((layer.body[0] as f32) * boost).round().min(255.0) as u8,
                            ((layer.body[1] as f32) * boost).round().min(255.0) as u8,
                            ((layer.body[2] as f32) * boost).round().min(255.0) as u8,
                        ];
                    }
                }
            }
        }
    }

    let data = pixmap.data_mut();
    for gy in 0..gh {
        let py0 = gy * 2;
        let row0 = py0 * LCD_WIDTH;
        let row1 = (py0 + 1) * LCD_WIDTH;
        for gx in 0..gw {
            let src = grid[gy * gw + gx];
            let r = ((BG[0] * INV_OP + (src[0] as i32) * OP) >> 8) as u8;
            let g = ((BG[1] * INV_OP + (src[1] as i32) * OP) >> 8) as u8;
            let b = ((BG[2] * INV_OP + (src[2] as i32) * OP) >> 8) as u8;
            let px0 = gx * 2;
            for off in [row0 + px0, row0 + px0 + 1, row1 + px0, row1 + px0 + 1] {
                let i = off * 4;
                data[i] = r;
                data[i + 1] = g;
                data[i + 2] = b;
                data[i + 3] = 255;
            }
        }
    }
}

fn render_admiralty_pixmap(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    wave_phase: f32,
) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(LCD_WIDTH as u32, LCD_HEIGHT as u32)
        .context("failed to allocate 640x150 pixmap")?;
    pixmap.fill(Color::from_rgba8(12, 7, 4, 255));
    draw_admiralty_waves(&mut pixmap, wave_phase);

    let font_bytes = load_system_font_bytes();
    let font = font_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice(b).ok());
    let bold_font = load_system_bold_font_bytes()
        .and_then(|b| FontRef::try_from_slice(b).ok());

    let card_w = 97.0f32;
    let card_h = 55.0f32;
    let col_gap = 6.0f32;
    let row_gap = 6.0f32;
    let left_x0 = 8.0f32;
    let right_x0 = 329.0f32;
    let (top_y0, bar_y, sep_y) = (30.0f32, 0.0f32, 25.0f32);

    let show_buoy = lcd_cfg.cell_num_px >= 1.0;
    let num_px = lcd_cfg.cell_num_px.clamp(6.0, 18.0);
    let buoy_d = if show_buoy {
        (num_px * 1.65).clamp(14.0, 28.0)
    } else {
        0.0
    };
    let base_label_px = lcd_cfg.cell_label_px.clamp(10.0, 24.0);

    for (idx, cell) in cells.iter().enumerate() {
        let row = idx / 6;
        let col = idx % 6;
        let x = if col < 3 {
            left_x0 + (col as f32) * (card_w + col_gap)
        } else {
            right_x0 + ((col - 3) as f32) * (card_w + col_gap)
        };
        let y = top_y0 + (row as f32) * (card_h + row_gap);
        let [ar, ag, ab] = cell.accent_rgb;

        let (badge_d, icon_px) = if cell.icon_bg {
            let bd = if cell.label.is_empty() {
                30.0f32
            } else {
                buoy_d.clamp(18.0, 28.0)
            };
            (bd, (bd * 0.68).round().max(12.0) as u32)
        } else {
            let bd = if cell.label.is_empty() {
                28.0f32
            } else {
                buoy_d.clamp(18.0, 26.0)
            };
            (bd, bd.round() as u32)
        };
        let icon = cell
            .icon_path
            .as_deref()
            .and_then(|p| load_cell_icon_pixmap(p, icon_px));
        let has_icon = icon.is_some();
        let left_badge_w = if has_icon {
            badge_d
        } else if show_buoy {
            buoy_d
        } else {
            0.0
        };

        let pad_l = 4.0f32;
        let pad_r = 10.0f32;
        let gap = if (has_icon || show_buoy) && !cell.label.is_empty() {
            6.0
        } else {
            0.0
        };
        let avail_text_w = (card_w - pad_l - pad_r - left_badge_w - gap).max(20.0);
        let mut font_px = base_label_px;
        if !cell.label.is_empty() && measure_text_width(font.as_ref(), &cell.label, font_px) > avail_text_w {
            font_px = (base_label_px - 3.5).max(10.0);
            if measure_text_width(font.as_ref(), &cell.label, font_px) > avail_text_w {
                font_px = (font_px - 2.5).max(10.0);
            }
        }
        let pill_w = card_w - 4.0;
        let pill_h = (buoy_d.max(left_badge_w).max(font_px + 4.0) + 8.0).clamp(28.0, 38.0);
        let pill_x = x + 2.0;
        let pill_y = y + (card_h - pill_h) * 0.5;
        let pill_r = pill_h * 0.5;

        // Solid #0C0704 plaque with 2x2 pixel-stipple outer halo over engraving waves
        draw_pixel_capsule_halo(&mut pixmap, [pill_x, pill_y, pill_w, pill_h], pill_r, 3.0);

        if cell.active {
            fill_rounded_rect_aa(
                &mut pixmap,
                [pill_x, pill_y, pill_w, pill_h],
                pill_r,
                Color::from_rgba8(ar, ag, ab, 72),
                false,
            );
        }

        // Crisp solid half-width waterline below the buoy pill
        let wl_y = (pill_y + pill_h + 2.0).min(y + card_h - 3.0) as i32;
        let wl_start = (pill_x + 8.0) as i32;
        let wl_len = (((pill_w - 12.0).max(8.0)) * 0.5) as i32;
        let solid_wl = [
            ((ar as f32) * 0.72).round() as u8,
            ((ag as f32) * 0.72).round() as u8,
            ((ab as f32) * 0.72).round() as u8,
        ];
        for i in 0..wl_len {
            blend_pixel(&mut pixmap, wl_start + i, wl_y, solid_wl, 1.0);
        }

        let mut cursor_x = pill_x + pad_l;
        if let Some(ref ic) = icon {
            let bcx = if cell.label.is_empty() {
                pill_x + pill_w * 0.5
            } else {
                cursor_x + badge_d * 0.5
            };
            let bcy = pill_y + pill_h * 0.5;
            if cell.icon_bg {
                fill_circle_crisp(&mut pixmap, bcx, bcy, badge_d * 0.5, Color::from_rgba8(ar, ag, ab, 255));
            }
            let ix = bcx - (icon_px as f32) * 0.5;
            let iy = bcy - (icon_px as f32) * 0.5;
            draw_icon_pixmap(&mut pixmap, ic, ix, iy);
            cursor_x += badge_d + gap;
        } else if show_buoy {
            let b_r = buoy_d * 0.5;
            let bcx = cursor_x + b_r;
            let bcy = pill_y + pill_h * 0.5;
            fill_circle_crisp(&mut pixmap, bcx, bcy, b_r, Color::from_rgba8(ar, ag, ab, 255));

            let luma = 0.299 * (ar as f32) + 0.587 * (ag as f32) + 0.114 * (ab as f32);
            let num_ink = if luma < 120.0 {
                [255, 243, 232]
            } else {
                [20, 13, 9]
            };
            let num_str = cell.key_num.to_string();
            let draw_num_px = num_px.min(buoy_d * 0.68);
            let num_font = bold_font.as_ref().or(font.as_ref());
            let nw = measure_text_width(num_font, &num_str, draw_num_px);
            let nx = (bcx - nw * 0.5).round();
            let ny = (bcy + draw_num_px * 0.35).round();
            draw_text_mode(
                &mut pixmap,
                num_font,
                &num_str,
                [nx, ny],
                draw_num_px,
                num_ink,
                Some(0.35),
            );
            cursor_x += buoy_d + gap;
        }

        if !cell.label.is_empty() {
            let label_y = pill_y + pill_h * 0.5 + font_px * 0.34;
            draw_text_crisp(
                &mut pixmap,
                font.as_ref(),
                &cell.label,
                cursor_x,
                label_y,
                font_px,
                [248, 236, 224],
            );
        }
    }

    // Solid #0C0704 status bar backdrop with 1px brass rule
    fill_rect(
        &mut pixmap,
        0.0,
        bar_y,
        LCD_WIDTH as f32,
        25.0,
        Color::from_rgba8(12, 7, 4, 255),
    );
    fill_rect(
        &mut pixmap,
        0.0,
        sep_y,
        LCD_WIDTH as f32,
        1.0,
        Color::from_rgba8(82, 71, 37, 255),
    );

    // Right-aligned Admiralty status badges first so the title never overlaps them
    let mut rx = (LCD_WIDTH as f32) - 8.0;
    let badge_y = bar_y + 3.0;
    let (led_bg, led_fg) = if status.led_on {
        (Color::from_rgba8(29, 57, 53, 255), [155, 228, 217])
    } else {
        (Color::from_rgba8(38, 25, 16, 255), [168, 142, 114])
    };
    rx = draw_badge_crisp(
        &mut pixmap,
        font.as_ref(),
        rx,
        badge_y,
        if status.led_on { "LED" } else { "NO LED" },
        led_bg,
        led_fg,
    );
    rx = draw_badge_crisp(
        &mut pixmap,
        font.as_ref(),
        rx,
        badge_y,
        &status.speed_label,
        Color::from_rgba8(42, 28, 18, 255),
        [236, 207, 104],
    );
    if status.dominant_axis {
        rx = draw_badge_crisp(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "DOM",
            Color::from_rgba8(63, 43, 29, 255),
            [254, 188, 144],
        );
    }
    if status.lock_translation {
        rx = draw_badge_crisp(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "T-LOCK",
            Color::from_rgba8(147, 43, 53, 255),
            [255, 242, 232],
        );
    }
    if status.lock_rotation {
        rx = draw_badge_crisp(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "R-LOCK",
            Color::from_rgba8(147, 43, 53, 255),
            [255, 242, 232],
        );
    }

    let badges_left_x = rx + 5.0;
    let title = format!(
        "{}  •  {} ({}/{})",
        status.profile_name,
        status.layer_name,
        status.layer_index + 1,
        status.layer_count.max(1)
    );
    let (fitted_title, title_x) = compute_status_title_layout(
        font.as_ref(),
        &title,
        14.0,
        lcd_cfg.status_position,
        badges_left_x,
    );
    draw_text_crisp(
        &mut pixmap,
        font.as_ref(),
        &fitted_title,
        title_x,
        bar_y + 17.0,
        14.0,
        [243, 227, 204], // #F3E3CC parchment
    );

    Ok(pixmap)
}

fn render_grid_pixmap_at(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    wave_phase: f32,
) -> Result<Pixmap> {
    if lcd_cfg.theme == LcdTheme::Admiralty {
        return render_admiralty_pixmap(status, cells, lcd_cfg, wave_phase);
    }
    render_classic_pixmap(status, cells, lcd_cfg)
}

fn render_classic_pixmap(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(LCD_WIDTH as u32, LCD_HEIGHT as u32)
        .context("failed to allocate 640x150 pixmap")?;
    pixmap.fill(Color::from_rgba8(0, 0, 0, 255));

    let font_bytes = load_system_font_bytes();
    let font = font_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice(b).ok());

    let card_w = 97.0f32;
    let card_h = 55.0f32;
    let col_gap = 6.0f32;
    let row_gap = 6.0f32;
    let left_x0 = 8.0f32;
    let right_x0 = 329.0f32;
    let (top_y0, bar_y, sep_y) = (30.0f32, 0.0f32, 25.0f32);
    let num_px = lcd_cfg.cell_num_px.clamp(9.0, 18.0);
    let base_label_px = lcd_cfg.cell_label_px.clamp(10.0, 24.0);

    for (idx, cell) in cells.iter().enumerate() {
        let row = idx / 6; // 0 = keys 1..6, 1 = keys 7..12
        let col = idx % 6;
        let x = if col < 3 {
            left_x0 + (col as f32) * (card_w + col_gap)
        } else {
            right_x0 + ((col - 3) as f32) * (card_w + col_gap)
        };
        let y = top_y0 + (row as f32) * (card_h + row_gap);

        let bg = if cell.active {
            Color::from_rgba8(46, 62, 88, 255)
        } else {
            Color::from_rgba8(24, 26, 32, 255)
        };
        fill_rounded_rect(&mut pixmap, x, y, card_w, card_h, 6.0, bg);

        let [ar, ag, ab] = cell.accent_rgb;
        fill_rect(
            &mut pixmap,
            x + 6.0,
            y + 2.0,
            card_w - 12.0,
            3.0,
            Color::from_rgba8(ar, ag, ab, 255),
        );

        if lcd_cfg.cell_num_px >= 1.0 {
            let num_str = cell.key_num.to_string();
            draw_text(
                &mut pixmap,
                font.as_ref(),
                &num_str,
                x + 6.0,
                y + 5.0 + num_px,
                num_px,
                [195, 204, 220],
            );
        }

        let (badge_d, icon_px) = if cell.icon_bg {
            let bd = if cell.label.is_empty() { 30.0f32 } else { 22.0f32 };
            (bd, (bd * 0.68).round().max(12.0) as u32)
        } else {
            let px = if cell.label.is_empty() { 28u32 } else { 20u32 };
            (px as f32, px)
        };
        let icon = cell
            .icon_path
            .as_deref()
            .and_then(|p| load_cell_icon_pixmap(p, icon_px));
        if let Some(ref ic) = icon {
            let bcx = x + card_w * 0.5;
            let bcy = if cell.label.is_empty() {
                y + card_h * 0.5 + 1.0
            } else {
                y + 7.0 + badge_d * 0.5
            };
            if cell.icon_bg {
                fill_circle_crisp(&mut pixmap, bcx, bcy, badge_d * 0.5, Color::from_rgba8(ar, ag, ab, 255));
            }
            draw_icon_pixmap(
                &mut pixmap,
                ic,
                bcx - (icon_px as f32) * 0.5,
                bcy - (icon_px as f32) * 0.5,
            );
        }

        if !cell.label.is_empty() {
            let mut font_px = base_label_px;
            let max_w = card_w - 12.0;
            if measure_text_width(font.as_ref(), &cell.label, font_px) > max_w {
                font_px = (base_label_px - 4.0).max(10.0);
            }
            let w = measure_text_width(font.as_ref(), &cell.label, font_px);
            let tx = x + ((card_w - w) * 0.5).max(5.0);
            let base_y = if icon.is_some() { y + 40.0 } else { y + 36.0 };
            let label_y = base_y + (font_px * 0.32);
            draw_text(
                &mut pixmap,
                font.as_ref(),
                &cell.label,
                tx,
                label_y.min(y + card_h - 6.0),
                font_px,
                [255, 255, 255],
            );
        }
    }

    // Status bar
    fill_rect(
        &mut pixmap,
        0.0,
        sep_y,
        LCD_WIDTH as f32,
        1.0,
        Color::from_rgba8(42, 46, 58, 255),
    );
    fill_rect(
        &mut pixmap,
        0.0,
        bar_y,
        LCD_WIDTH as f32,
        25.0,
        Color::from_rgba8(14, 16, 22, 255),
    );

    // Right-aligned status badges first so the title never overlaps them
    let mut rx = (LCD_WIDTH as f32) - 8.0;
    let badge_y = bar_y + 3.0;
    let led_bg = if status.led_on {
        Color::from_rgba8(14, 116, 144, 255)
    } else {
        Color::from_rgba8(39, 45, 58, 255)
    };
    rx = draw_badge(
        &mut pixmap,
        font.as_ref(),
        rx,
        badge_y,
        if status.led_on { "LED" } else { "NO LED" },
        led_bg,
        if status.led_on { [224, 247, 255] } else { [150, 160, 180] },
    );
    rx = draw_badge(
        &mut pixmap,
        font.as_ref(),
        rx,
        badge_y,
        &status.speed_label,
        Color::from_rgba8(44, 53, 72, 255),
        [225, 232, 245],
    );
    if status.dominant_axis {
        rx = draw_badge(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "DOM",
            Color::from_rgba8(109, 40, 217, 255),
            [245, 240, 255],
        );
    }
    if status.lock_translation {
        rx = draw_badge(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "T-LOCK",
            Color::from_rgba8(180, 83, 9, 255),
            [255, 243, 224],
        );
    }
    if status.lock_rotation {
        rx = draw_badge(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "R-LOCK",
            Color::from_rgba8(185, 28, 28, 255),
            [255, 232, 232],
        );
    }

    let badges_left_x = rx + 5.0;
    let title = format!(
        "{}  •  {} ({}/{})",
        status.profile_name,
        status.layer_name,
        status.layer_index + 1,
        status.layer_count.max(1)
    );
    let (fitted_title, title_x) = compute_status_title_layout(
        font.as_ref(),
        &title,
        14.0,
        lcd_cfg.status_position,
        badges_left_x,
    );
    draw_text(
        &mut pixmap,
        font.as_ref(),
        &fitted_title,
        title_x,
        bar_y + 17.0,
        14.0,
        [235, 240, 248],
    );

    Ok(pixmap)
}

/// Renders the 640x150 2x6 SpaceMouse Enterprise LCD UI using custom layout/font settings
/// and wave animation phase, converting it to BGR565 with Silent PWM brightness scaling.
pub fn render_grid_with_cfg_at(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
    wave_phase: f32,
) -> Result<Vec<u16>> {
    let pixmap = render_grid_pixmap_at(status, cells, lcd_cfg, wave_phase)?;
    Ok(pixmap_to_bgr565(&pixmap, soft_brightness))
}

/// Renders the 640x150 2x6 SpaceMouse Enterprise LCD UI using custom layout/font settings
/// and converts it to BGR565 with Silent PWM software brightness scaling applied.
pub fn render_grid_with_cfg(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
) -> Result<Vec<u16>> {
    render_grid_with_cfg_at(status, cells, lcd_cfg, soft_brightness, 0.0)
}

/// Renders the 640x150 2x6 SpaceMouse Enterprise LCD UI in memory and converts it
/// to BGR565 with Silent PWM software brightness scaling applied.
pub fn render_grid(
    status: &HudStatus,
    cells: &[CellView; 12],
    soft_brightness: f32,
) -> Result<Vec<u16>> {
    render_grid_with_cfg(status, cells, &LcdConfig::default(), soft_brightness)
}

fn encode_pixmap_png_scaled(mut pixmap: Pixmap, soft_brightness: f32) -> Result<Vec<u8>> {
    let scale = soft_brightness.clamp(0.05, 1.0);
    if (scale - 1.0).abs() > f32::EPSILON {
        for px in pixmap.data_mut().as_chunks_mut::<4>().0 {
            px[0] = ((px[0] as f32) * scale).round().clamp(0.0, 255.0) as u8;
            px[1] = ((px[1] as f32) * scale).round().clamp(0.0, 255.0) as u8;
            px[2] = ((px[2] as f32) * scale).round().clamp(0.0, 255.0) as u8;
            px[3] = 255;
        }
    }
    pixmap.encode_png().context("failed to encode LCD preview PNG")
}

/// Renders the 640x150 LCD grid at the given wave phase to a PNG preview matching Silent PWM scaling.
pub fn render_grid_png_at(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
    wave_phase: f32,
) -> Result<Vec<u8>> {
    let pixmap = render_grid_pixmap_at(status, cells, lcd_cfg, wave_phase)?;
    encode_pixmap_png_scaled(pixmap, soft_brightness)
}

/// Renders the 640x150 LCD grid to a PNG preview matching Silent PWM brightness scaling.
pub fn render_grid_png(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
) -> Result<Vec<u8>> {
    render_grid_png_at(status, cells, lcd_cfg, soft_brightness, 0.0)
}

fn pixmap_to_bgr565(pixmap: &Pixmap, soft_brightness: f32) -> Vec<u16> {
    let data = pixmap.data();
    let mut bgr565 = Vec::with_capacity(LCD_WIDTH * LCD_HEIGHT);
    for px in data.as_chunks::<4>().0 {
        let a = px[3];
        let (r, g, b) = if a == 255 {
            (px[0], px[1], px[2])
        } else if a == 0 {
            (0, 0, 0)
        } else {
            let af = a as f32 / 255.0;
            (
                ((px[0] as f32) / af).min(255.0) as u8,
                ((px[1] as f32) / af).min(255.0) as u8,
                ((px[2] as f32) / af).min(255.0) as u8,
            )
        };
        bgr565.push(scale_rgb_to_bgr565(r, g, b, soft_brightness));
    }
    bgr565
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetLine {
    pub author: Option<String>,
    pub color: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Default)]
pub struct NowPlayingView {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: MediaPlaybackState,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// Decoded cover art mosaic `(width, height, rgba_bytes)` where width/height <= 64.
    pub cover_rgba: Option<Arc<(u32, u32, Vec<u8>)>>,
    /// 24 normalized spectrum bars in 0.0..=1.0.
    pub bars: [f32; 24],
    /// True when WASAPI loopback sees live audio signal (false under WASAPI Exclusive or silence).
    pub has_audio_signal: bool,
}

/// Decodes album art bytes into a square, lightly quantized RGBA mosaic for fast LZ77 compression.
pub fn decode_cover_mosaic_rgba(bytes: &[u8], size: u32) -> Option<Arc<(u32, u32, Vec<u8>)>> {
    if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 || size == 0 || size > 64 {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let w = img.width();
    let h = img.height();
    let side = w.min(h);
    if side == 0 {
        return None;
    }
    let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let resized = cropped.resize_exact(size, size, image::imageops::FilterType::Triangle);
    let mut rgba = resized.to_rgba8();
    for px in rgba.pixels_mut() {
        px[0] &= 0xF0;
        px[1] &= 0xF0;
        px[2] &= 0xF0;
        px[3] = 255;
    }
    Some(Arc::new((size, size, rgba.into_raw())))
}

fn truncate_text_to_width(font: Option<&FontRef<'_>>, text: &str, px: f32, max_w: f32) -> String {
    if measure_text_width(font, text, px) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        let candidate = format!("{out}...");
        if measure_text_width(font, &candidate, px) > max_w {
            out.pop();
            break;
        }
    }
    if out.is_empty() {
        "...".to_string()
    } else {
        format!("{out}...")
    }
}

fn format_mm_ss(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

fn draw_cover_mosaic(pixmap: &mut Pixmap, x0: usize, y0: usize, box_size: usize, cw: u32, ch: u32, rgba: &[u8]) {
    if cw == 0 || ch == 0 || rgba.len() < (cw as usize) * (ch as usize) * 4 {
        return;
    }
    let data = pixmap.data_mut();
    for dy in 0..box_size {
        let py = y0 + dy;
        if py >= LCD_HEIGHT {
            break;
        }
        let sy = (dy * (ch as usize)) / box_size;
        for dx in 0..box_size {
            let px = x0 + dx;
            if px >= LCD_WIDTH {
                break;
            }
            let sx = (dx * (cw as usize)) / box_size;
            let src_i = (sy * (cw as usize) + sx) * 4;
            let dst_i = (py * LCD_WIDTH + px) * 4;
            data[dst_i] = rgba[src_i];
            data[dst_i + 1] = rgba[src_i + 1];
            data[dst_i + 2] = rgba[src_i + 2];
            data[dst_i + 3] = 255;
        }
    }
}

fn render_now_playing_pixmap(view: &NowPlayingView) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(LCD_WIDTH as u32, LCD_HEIGHT as u32)
        .context("failed to allocate 640x150 pixmap")?;
    pixmap.fill(Color::from_rgba8(12, 7, 4, 255));

    let font_bytes = load_system_font_bytes();
    let font = font_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice(b).ok());
    let bold_font = load_system_bold_font_bytes()
        .and_then(|b| FontRef::try_from_slice(b).ok());
    let title_font = bold_font.as_ref().or(font.as_ref());

    // Left album art frame (100x100 inside 1px brass border)
    fill_rect(&mut pixmap, 11.0, 11.0, 102.0, 102.0, Color::from_rgba8(130, 88, 62, 255));
    fill_rect(&mut pixmap, 12.0, 12.0, 100.0, 100.0, Color::from_rgba8(20, 13, 9, 255));
    if let Some(ref cover) = view.cover_rgba {
        let (cw, ch, ref rgba) = **cover;
        draw_cover_mosaic(&mut pixmap, 12, 12, 100, cw, ch, rgba);
    } else {
        // Admiralty brass/patina vinyl-compass emblem
        fill_circle_crisp(&mut pixmap, 62.0, 62.0, 34.0, Color::from_rgba8(236, 207, 104, 255));
        fill_circle_crisp(&mut pixmap, 62.0, 62.0, 31.0, Color::from_rgba8(12, 7, 4, 255));
        fill_circle_crisp(&mut pixmap, 62.0, 62.0, 21.0, Color::from_rgba8(78, 168, 155, 255));
        fill_circle_crisp(&mut pixmap, 62.0, 62.0, 18.0, Color::from_rgba8(20, 13, 9, 255));
        fill_circle_crisp(&mut pixmap, 62.0, 62.0, 6.0, Color::from_rgba8(254, 188, 144, 255));
    }

    // Status badge top-right
    let (st_label, st_bg, st_fg) = match view.status {
        MediaPlaybackState::Playing => ("PLAY", Color::from_rgba8(29, 57, 53, 255), [155, 228, 217]),
        MediaPlaybackState::Paused => ("PAUSE", Color::from_rgba8(42, 28, 18, 255), [236, 207, 104]),
        MediaPlaybackState::Stopped => ("IDLE", Color::from_rgba8(38, 25, 16, 255), [168, 142, 114]),
    };
    let badge_left = draw_badge_crisp(&mut pixmap, font.as_ref(), 628.0, 10.0, st_label, st_bg, st_fg);

    // Track title & artist/album
    let title_max_w = (badge_left - 126.0 - 8.0).max(120.0);
    if view.title.trim().is_empty() {
        draw_text_crisp(&mut pixmap, title_font, "No active media", 126.0, 30.0, 20.0, [168, 142, 114]);
    } else {
        let title_str = truncate_text_to_width(title_font, view.title.trim(), 20.0, title_max_w);
        draw_text_crisp(&mut pixmap, title_font, &title_str, 126.0, 30.0, 20.0, [243, 227, 204]);
    }

    let sub = match (view.artist.trim().is_empty(), view.album.trim().is_empty()) {
        (false, false) => format!("{}  •  {}", view.artist.trim(), view.album.trim()),
        (false, true) => view.artist.trim().to_string(),
        (true, false) => view.album.trim().to_string(),
        (true, true) => String::new(),
    };
    if !sub.is_empty() {
        let sub_str = truncate_text_to_width(font.as_ref(), &sub, 14.0, 500.0);
        draw_text_crisp(&mut pixmap, font.as_ref(), &sub_str, 126.0, 50.0, 14.0, [254, 188, 144]);
    }

    // 24-bar segmented Admiralty spectrum (x=126..626, y=64..114)
    let spec_x0 = 126.0f32;
    let bar_w = 16.0f32;
    let gap = 5.0f32;
    let seg_h = 4.0f32;
    let seg_gap = 2.0f32;
    let base_y = 112.0f32;

    for (i, &val) in view.bars.iter().enumerate() {
        let bx = spec_x0 + (i as f32) * (bar_w + gap);
        // Subtle anchor tick
        fill_rect(&mut pixmap, bx, base_y, bar_w, 2.0, Color::from_rgba8(42, 28, 18, 255));
        let lit = (val.clamp(0.0, 1.0) * 8.0).round() as usize;
        for seg in 0..lit.min(8) {
            let sy = base_y - ((seg as f32 + 1.0) * seg_h + (seg as f32) * seg_gap);
            let col = match seg {
                0..=3 => Color::from_rgba8(78, 168, 155, 255),
                4..=6 => Color::from_rgba8(236, 207, 104, 255),
                _ => Color::from_rgba8(254, 188, 144, 255),
            };
            fill_rect(&mut pixmap, bx, sy, bar_w, seg_h, col);
        }
    }

    if view.status == MediaPlaybackState::Playing && !view.has_audio_signal {
        let hint = "NO LOOPBACK";
        let hw = measure_text_width(font.as_ref(), hint, 11.0);
        draw_text_crisp(&mut pixmap, font.as_ref(), hint, 626.0 - hw, 72.0, 11.0, [130, 88, 62]);
    }

    // Bottom progress & MEDIA badge bar (y=125..150)
    fill_rect(&mut pixmap, 0.0, 125.0, LCD_WIDTH as f32, 25.0, Color::from_rgba8(12, 7, 4, 255));
    fill_rect(&mut pixmap, 0.0, 125.0, LCD_WIDTH as f32, 1.0, Color::from_rgba8(82, 71, 37, 255));

    let pos_str = format_mm_ss(view.position_ms);
    let dur_str = format_mm_ss(view.duration_ms);
    draw_text_crisp(&mut pixmap, font.as_ref(), &pos_str, 12.0, 142.0, 13.0, [243, 227, 204]);
    let pos_w = measure_text_width(font.as_ref(), &pos_str, 13.0);

    let rx = draw_badge_crisp(
        &mut pixmap,
        font.as_ref(),
        632.0,
        128.0,
        "MEDIA",
        Color::from_rgba8(29, 57, 53, 255),
        [155, 228, 217],
    );
    let dur_w = measure_text_width(font.as_ref(), &dur_str, 13.0);
    let dur_x = rx - dur_w - 6.0;
    draw_text_crisp(&mut pixmap, font.as_ref(), &dur_str, dur_x, 142.0, 13.0, [168, 142, 114]);

    let bar_x = (12.0 + pos_w + 10.0).max(64.0);
    let bar_w_total = (dur_x - 12.0 - bar_x).max(80.0);
    fill_rect(&mut pixmap, bar_x, 135.0, bar_w_total, 6.0, Color::from_rgba8(38, 25, 16, 255));
    if view.duration_ms > 0 {
        let frac = ((view.position_ms as f64) / (view.duration_ms as f64)).clamp(0.0, 1.0) as f32;
        let fill_w = (bar_w_total * frac).round();
        if fill_w >= 1.0 {
            fill_rect(&mut pixmap, bar_x, 135.0, fill_w, 6.0, Color::from_rgba8(236, 207, 104, 255));
            let tip_w = fill_w.min(3.0);
            fill_rect(
                &mut pixmap,
                bar_x + fill_w - tip_w,
                135.0,
                tip_w,
                6.0,
                Color::from_rgba8(155, 228, 217, 255),
            );
        }
    }

    Ok(pixmap)
}

/// Renders the 640x150 Admiralty Now Playing + 24-band spectrum widget with Silent PWM scaling.
pub fn render_now_playing(view: &NowPlayingView, soft_brightness: f32) -> Result<Vec<u16>> {
    let pixmap = render_now_playing_pixmap(view)?;
    Ok(pixmap_to_bgr565(&pixmap, soft_brightness))
}

/// Renders the 640x150 Admiralty Now Playing widget to a PNG preview matching Silent PWM scaling.
pub fn render_now_playing_png(view: &NowPlayingView, soft_brightness: f32) -> Result<Vec<u8>> {
    let pixmap = render_now_playing_pixmap(view)?;
    encode_pixmap_png_scaled(pixmap, soft_brightness)
}

/// Renders a generic 640x150 text widget (for Twitch chat, OBS status, or custom feeds)
/// with Silent PWM scaling.
pub fn render_text_widget(
    title: &str,
    lines: &[WidgetLine],
    soft_brightness: f32,
) -> Result<Vec<u16>> {
    let mut pixmap = Pixmap::new(LCD_WIDTH as u32, LCD_HEIGHT as u32)
        .context("failed to allocate 640x150 pixmap")?;
    pixmap.fill(Color::from_rgba8(0, 0, 0, 255));

    let font_bytes = load_system_font_bytes();
    let font = font_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice(b).ok());

    fill_rect(
        &mut pixmap,
        0.0,
        0.0,
        LCD_WIDTH as f32,
        22.0,
        Color::from_rgba8(16, 20, 30, 255),
    );
    fill_rect(
        &mut pixmap,
        0.0,
        22.0,
        LCD_WIDTH as f32,
        1.0,
        Color::from_rgba8(42, 48, 64, 255),
    );
    draw_text(
        &mut pixmap,
        font.as_ref(),
        title,
        8.0,
        16.0,
        14.0,
        [147, 197, 253],
    );

    let max_rows = 5usize;
    let start = lines.len().saturating_sub(max_rows);
    let visible = &lines[start..];
    let row_h = 23.0f32;
    let mut baseline_y = 44.0f32;

    for line in visible {
        let mut x = 8.0f32;
        if let Some(ref author) = line.author {
            let prefix = format!("{author}: ");
            let rgb = parse_hex_rgb(line.color.as_deref(), [96, 165, 250]);
            draw_text(&mut pixmap, font.as_ref(), &prefix, x, baseline_y, 17.0, rgb);
            x += measure_text_width(font.as_ref(), &prefix, 17.0);
        }
        draw_text(
            &mut pixmap,
            font.as_ref(),
            &line.text,
            x,
            baseline_y,
            17.0,
            [242, 245, 250],
        );
        baseline_y += row_h;
    }

    Ok(pixmap_to_bgr565(&pixmap, soft_brightness))
}

/// Renders a floating Admiralty v7 layer-switch OSD toast into premultiplied BGRA bytes
/// with transparent rounded corners for Win32 `UpdateLayeredWindow`.
pub fn render_osd_toast_bgra(
    profile: &str,
    layer: &str,
    badge: &str,
    is_global_overlay: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    let font_bytes = load_system_font_bytes();
    let font = font_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice(b).ok());

    let badge_w = measure_text_width(font.as_ref(), badge, 12.0) + 14.0;
    let prof_w = measure_text_width(font.as_ref(), profile, 13.0);
    let layer_w = measure_text_width(font.as_ref(), layer, 18.0);
    let text_w = prof_w.max(layer_w);
    let w = ((26.0 + text_w + 14.0 + badge_w + 14.0).ceil() as u32).clamp(240, 380);
    let h = 66u32;

    let mut pixmap = Pixmap::new(w, h)?;
    let accent = if is_global_overlay {
        Color::from_rgba8(78, 168, 155, 235) // #4EA89B patina
    } else {
        Color::from_rgba8(236, 207, 104, 235) // #ECCF68 brass
    };
    fill_rounded_rect(&mut pixmap, 0.0, 0.0, w as f32, h as f32, 12.0, accent);
    fill_rounded_rect(
        &mut pixmap,
        1.5,
        1.5,
        (w as f32) - 3.0,
        (h as f32) - 3.0,
        10.5,
        Color::from_rgba8(20, 13, 9, 242), // #140D09 dark mahogany
    );
    fill_rounded_rect(&mut pixmap, 12.0, 14.0, 3.5, 38.0, 1.75, accent);

    let (badge_bg, badge_fg) = if is_global_overlay {
        (Color::from_rgba8(29, 57, 53, 255), [155, 228, 217])
    } else {
        (Color::from_rgba8(42, 28, 18, 255), [236, 207, 104])
    };
    let next_x = draw_badge(
        &mut pixmap,
        font.as_ref(),
        (w as f32) - 12.0,
        24.0,
        badge,
        badge_bg,
        badge_fg,
    );
    let badge_left_x = next_x + 5.0;
    let avail_w = (badge_left_x - 36.0).max(80.0);

    let fitted_profile = fit_text_to_width(font.as_ref(), profile, 13.0, avail_w);
    let fitted_layer = fit_text_to_width(font.as_ref(), layer, 18.0, avail_w);
    draw_text(
        &mut pixmap,
        font.as_ref(),
        &fitted_profile,
        26.0,
        26.0,
        13.0,
        [254, 188, 144], // #FEBC90 warm peach
    );
    draw_text(
        &mut pixmap,
        font.as_ref(),
        &fitted_layer,
        26.0,
        49.0,
        18.0,
        [243, 227, 204], // #F3E3CC parchment
    );

    let rgba = pixmap.data();
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(px[3]);
    }
    Some((w, h, bgra))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::lcd::{encode_frame_packets, HEADER_SIZE, LCD_PIXEL_COUNT, MAX_COMPRESSED_SIZE};

    #[test]
    fn test_render_grid_fits_single_packet() {
        let cfg = AppConfig::default_starter();
        let profile = cfg.match_profile(Some("Plasticity.exe"));
        let status = hud_status_from_profile(profile, 0, true);
        let cells = cells_from_layer(&profile.layers[0]);

        let bitmap = render_grid(&status, &cells, 0.5).unwrap();
        assert_eq!(bitmap.len(), LCD_PIXEL_COUNT);
        assert!(bitmap.iter().any(|&px| px != bitmap[0]));

        let packets = encode_frame_packets(&bitmap).unwrap();
        assert_eq!(packets.len(), 1, "2x6 UI grid should compress into 1 packet");
        assert!(packets[0].len() <= HEADER_SIZE + MAX_COMPRESSED_SIZE);
    }

    #[test]
    fn test_render_text_widget_fits_single_packet() {
        let lines = vec![
            WidgetLine {
                author: Some("dirdomoy".to_string()),
                color: Some("#38BDF8".to_string()),
                text: "Testing LCD Widget API".to_string(),
            },
            WidgetLine {
                author: Some("viewer".to_string()),
                color: Some("#F472B6".to_string()),
                text: "Looks crisp at 50% Silent PWM!".to_string(),
            },
        ];
        let bitmap = render_text_widget("Twitch Chat", &lines, 0.5).unwrap();
        assert_eq!(bitmap.len(), LCD_PIXEL_COUNT);
        let packets = encode_frame_packets(&bitmap).unwrap();
        assert_eq!(packets.len(), 1);
        assert!(packets[0].len() <= HEADER_SIZE + MAX_COMPRESSED_SIZE);
    }

    #[test]
    fn test_render_grid_png_all_positions() {
        let cfg = AppConfig::default_starter();
        let profile = cfg.match_profile(Some("Plasticity.exe"));
        let status = hud_status_from_profile(profile, 0, true);
        let cells = cells_from_layer(&profile.layers[0]);

        for pos in [LcdStatusPosition::Top, LcdStatusPosition::TopCenter] {
            let lcd_cfg = LcdConfig {
                status_position: pos,
                cell_label_px: 16.0,
                cell_num_px: 14.0,
                ..LcdConfig::default()
            };
            let png = render_grid_png(&status, &cells, &lcd_cfg, 0.7).unwrap();
            assert!(png.len() > 100);
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        }
    }

    #[test]
    fn test_admiralty_and_classic_themes_fit_single_packet() {
        let cfg = AppConfig::default_starter();
        let profile = cfg.match_profile(Some("Plasticity.exe"));
        let status = hud_status_from_profile(profile, 0, true);
        let cells = cells_from_layer(&profile.layers[0]);

        for (theme, phase, num_px) in [
            (LcdTheme::Admiralty, 0.0, 13.0),
            (LcdTheme::Admiralty, 1.5, 13.0),
            (LcdTheme::Admiralty, 0.0, 0.0),
            (LcdTheme::Classic, 0.0, 13.0),
        ] {
            let lcd_cfg = LcdConfig {
                theme,
                cell_num_px: num_px,
                ..LcdConfig::default()
            };
            let bmp = render_grid_with_cfg_at(&status, &cells, &lcd_cfg, 0.5, phase).unwrap();
            assert_eq!(bmp.len(), LCD_PIXEL_COUNT);
            let packets = encode_frame_packets(&bmp).unwrap();
            assert_eq!(
                packets.len(),
                1,
                "theme={theme:?} phase={phase} num_px={num_px} should fit in 1 USB packet"
            );
            assert!(packets[0].len() <= HEADER_SIZE + MAX_COMPRESSED_SIZE);
        }

        // Sweep 300 wave phases on the Desktop profile to verify deflate stream integrity,
        // single-packet fit, fixed Huffman header, and compressed payload size range.
        let desktop = cfg.match_profile(None);
        let d_status = hud_status_from_profile(desktop, 0, true);
        let d_cells = cells_from_layer(&desktop.layers[0]);
        let d_lcd_cfg = LcdConfig {
            theme: LcdTheme::Admiralty,
            cell_label_px: 18.0,
            cell_num_px: 16.0,
            status_position: LcdStatusPosition::TopCenter,
            ..LcdConfig::default()
        };
        let mut min_len = usize::MAX;
        let mut max_len = 0usize;
        let mut multi_pkt = 0usize;
        let mut non_fixed_btype = 0usize;
        let mut bad_roundtrip = 0usize;
        for step in 0..300 {
            let phase = (step as f32) * 0.11;
            let bmp = render_grid_with_cfg_at(&d_status, &d_cells, &d_lcd_cfg, 0.5, phase).unwrap();
            let packets = encode_frame_packets(&bmp).unwrap();
            if packets.len() != 1 {
                multi_pkt += 1;
                continue;
            }
            let payload = &packets[0][HEADER_SIZE..];
            let clen = payload.len();
            min_len = min_len.min(clen);
            max_len = max_len.max(clen);
            if (payload[0] >> 1) & 0x03 != 1 {
                non_fixed_btype += 1;
            }
            match miniz_oxide::inflate::decompress_to_vec(payload) {
                Ok(raw) if raw.len() == LCD_PIXEL_COUNT * 2 => {}
                _ => bad_roundtrip += 1,
            }
        }
        println!(
            "Admiralty 300-frame sweep: min_len={min_len}, max_len={max_len}, multi_pkt={multi_pkt}, non_fixed_btype={non_fixed_btype}, bad_roundtrip={bad_roundtrip}"
        );
        assert_eq!(multi_pkt, 0, "expected all 300 Desktop Admiralty frames in 1 packet");
        assert_eq!(non_fixed_btype, 0, "expected fixed Huffman BTYPE=01 in all 300 frames");
        assert_eq!(bad_roundtrip, 0, "expected valid raw deflate round-trip in all 300 frames");
        assert!(
            max_len < 12_000,
            "engraved 1-bit Admiralty frame should stay compact, got {max_len}"
        );
    }

    #[test]
    fn test_render_grid_with_svg_and_png_icons() {
        let dir = std::env::temp_dir().join("wturval_icon_test");
        let _ = fs::create_dir_all(&dir);
        let svg_path = dir.join("test_icon.svg");
        let png_path = dir.join("test_icon.png");

        fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="5" fill="#000000"/></svg>"##,
        )
        .unwrap();

        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([78, 168, 155, 255]));
        img.save(&png_path).unwrap();

        let mut cfg = AppConfig::default_starter();
        cfg.profiles[0].layers[0].lcd_cells[0].icon =
            Some(svg_path.to_string_lossy().to_string());
        cfg.profiles[0].layers[0].lcd_cells[0].icon_bg = true;
        cfg.profiles[0].layers[0].lcd_cells[0].accent = Some("#4EA89B".to_string());
        cfg.profiles[0].layers[0].lcd_cells[1].icon =
            Some(png_path.to_string_lossy().to_string());
        cfg.profiles[0].layers[0].lcd_cells[1].label.clear();

        let profile = &cfg.profiles[0];
        let status = hud_status_from_profile(profile, 0, true);
        let cells = cells_from_layer(&profile.layers[0]);

        for theme in [LcdTheme::Admiralty, LcdTheme::Classic] {
            let lcd_cfg = LcdConfig {
                theme,
                ..LcdConfig::default()
            };
            let pixmap = render_grid_pixmap_at(&status, &cells, &lcd_cfg, 0.0).unwrap();
            let has_accent_bg = pixmap
                .pixels()
                .iter()
                .any(|p| p.red() == 78 && p.green() == 168 && p.blue() == 155);
            assert!(
                has_accent_bg,
                "theme={theme:?} should render buoy accent background behind black icon"
            );

            let bmp = render_grid_with_cfg_at(&status, &cells, &lcd_cfg, 0.7, 0.0).unwrap();
            assert_eq!(bmp.len(), LCD_PIXEL_COUNT);
            let packets = encode_frame_packets(&bmp).unwrap();
            assert_eq!(packets.len(), 1);
            assert!(packets[0].len() <= HEADER_SIZE + MAX_COMPRESSED_SIZE);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_render_now_playing_fits_single_packet() {
        let mut img = image::RgbaImage::new(64, 64);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([((x * 4) % 255) as u8, ((y * 4) % 255) as u8, 128, 255]);
        }
        let mut png_bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img.clone())
            .write_to(&mut png_bytes, image::ImageFormat::Png)
            .unwrap();
        let cover = decode_cover_mosaic_rgba(png_bytes.get_ref(), 50);
        assert!(cover.is_some());

        let mut webp_bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut webp_bytes, image::ImageFormat::WebP)
            .unwrap();
        let webp_cover = decode_cover_mosaic_rgba(webp_bytes.get_ref(), 50);
        assert!(webp_cover.is_some(), "WebP cover decoding must succeed");

        let mut bars = [0.0f32; 24];
        for (i, b) in bars.iter_mut().enumerate() {
            *b = ((i as f32) / 23.0 * std::f32::consts::PI).sin().abs();
        }
        let active_view = NowPlayingView {
            title: "Submarine Telemetry — Live Mix (Extended Version)".to_string(),
            artist: "Admiralty Brass".to_string(),
            album: "Portolan Sessions".to_string(),
            status: MediaPlaybackState::Playing,
            position_ms: 95_000,
            duration_ms: 215_000,
            cover_rgba: cover,
            bars,
            has_audio_signal: true,
        };

        let preview_png = render_now_playing_png(&active_view, 0.7).unwrap();
        assert_eq!(&preview_png[..8], b"\x89PNG\r\n\x1a\n");

        for view in [active_view, NowPlayingView::default()] {
            let bmp = render_now_playing(&view, 0.5).unwrap();
            assert_eq!(bmp.len(), LCD_PIXEL_COUNT);
            let packets = encode_frame_packets(&bmp).unwrap();
            assert_eq!(packets.len(), 1, "NowPlaying frame must fit in 1 USB packet");
            let payload_len = packets[0].len() - HEADER_SIZE;
            assert!(
                payload_len < 14_000,
                "NowPlaying Z_FIXED payload should be < 14000 bytes, got {payload_len}"
            );
        }
    }

    #[test]
    fn test_compute_status_title_layout_never_overlaps_badges() {
        let font_bytes = load_system_font_bytes();
        let font = font_bytes
            .as_deref()
            .and_then(|b| FontRef::try_from_slice(b).ok());
        let long_title = "Very Long Application Profile Name  •  Global: Sculpting Layer (2/4)";
        let badges_left_x = 410.0;
        for pos in [LcdStatusPosition::Top, LcdStatusPosition::TopCenter] {
            let (fitted, x) =
                compute_status_title_layout(font.as_ref(), long_title, 14.0, pos, badges_left_x);
            let w = measure_text_width(font.as_ref(), &fitted, 14.0);
            assert!(x >= 10.0);
            assert!(
                x + w <= badges_left_x - 8.0 + 0.5,
                "title right edge {} overlapped badge left {} for {pos:?}",
                x + w,
                badges_left_x
            );
        }
    }

    #[test]
    fn test_render_osd_toast_bgra_layout() {
        let (w, h, bgra) = render_osd_toast_bgra("Plasticity", "Layer 2", "2/3", false).unwrap();
        assert!((240..=380).contains(&w));
        assert_eq!(h, 66);
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        // Top-left corner outside rounded rect must be transparent
        assert_eq!(bgra[3], 0);
        // Interior center pixel must be opaque
        let mid = (((h / 2) * w + (w / 2)) * 4) as usize;
        assert!(bgra[mid + 3] > 200);
    }
}
