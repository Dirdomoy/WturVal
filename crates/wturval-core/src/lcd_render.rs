use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use anyhow::{Context, Result};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

use crate::config::{LayerConfig, LcdConfig, LcdStatusPosition, ProfileConfig};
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

pub fn cells_from_layer(layer: &LayerConfig) -> [CellView; 12] {
    std::array::from_fn(|i| {
        let cfg = layer.lcd_cells.get(i);
        CellView {
            key_num: (i + 1) as u8,
            label: cfg.map(|c| c.label.clone()).unwrap_or_default(),
            accent_rgb: parse_hex_rgb(cfg.and_then(|c| c.accent.as_deref()), [59, 130, 246]),
            active: false,
        }
    })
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

fn fill_rounded_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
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
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(color);
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn blend_pixel(pixmap: &mut Pixmap, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= LCD_WIDTH as i32 || y >= LCD_HEIGHT as i32 || alpha <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let idx = ((y as usize) * LCD_WIDTH + (x as usize)) * 4;
    let data = pixmap.data_mut();
    for c in 0..3 {
        let bg = data[idx + c] as f32;
        let fg = rgb[c] as f32;
        data[idx + c] = (bg * (1.0 - a) + fg * a).round().clamp(0.0, 255.0) as u8;
    }
    data[idx + 3] = 255;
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
                blend_pixel(pixmap, ox + (gx as i32), oy + (gy as i32), rgb, cov);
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
    let text_w = measure_text_width(font, text, 12.0);
    let w = text_w + 12.0;
    let x = right_x - w;
    fill_rounded_rect(pixmap, x, y, w, 18.0, 4.0, bg);
    draw_text(pixmap, font, text, x + 6.0, y + 13.0, 12.0, fg);
    x - 5.0
}

fn render_grid_pixmap(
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
    let (top_y0, bar_y, sep_y) = match lcd_cfg.status_position {
        LcdStatusPosition::Top => (30.0f32, 0.0f32, 25.0f32),
        LcdStatusPosition::BottomLeft | LcdStatusPosition::BottomCenter => (4.0f32, 125.0f32, 124.0f32),
    };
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

        if !cell.label.is_empty() {
            let mut font_px = base_label_px;
            let max_w = card_w - 12.0;
            if measure_text_width(font.as_ref(), &cell.label, font_px) > max_w {
                font_px = (base_label_px - 4.0).max(10.0);
            }
            let w = measure_text_width(font.as_ref(), &cell.label, font_px);
            let tx = x + ((card_w - w) * 0.5).max(5.0);
            let label_y = y + 36.0 + (font_px * 0.32);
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

    let title = format!(
        "{}  •  {} ({}/{})",
        status.profile_name,
        status.layer_name,
        status.layer_index + 1,
        status.layer_count.max(1)
    );
    let title_x = match lcd_cfg.status_position {
        LcdStatusPosition::BottomCenter => {
            let w = measure_text_width(font.as_ref(), &title, 14.0);
            ((LCD_WIDTH as f32) - w) * 0.5
        }
        LcdStatusPosition::BottomLeft | LcdStatusPosition::Top => 10.0,
    };
    draw_text(
        &mut pixmap,
        font.as_ref(),
        &title,
        title_x.max(10.0),
        bar_y + 17.0,
        14.0,
        [235, 240, 248],
    );

    // Right-aligned status badges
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
        draw_badge(
            &mut pixmap,
            font.as_ref(),
            rx,
            badge_y,
            "R-LOCK",
            Color::from_rgba8(185, 28, 28, 255),
            [255, 232, 232],
        );
    }

    Ok(pixmap)
}

/// Renders the 640x150 2x6 SpaceMouse Enterprise LCD UI using custom layout/font settings
/// and converts it to BGR565 with Silent PWM software brightness scaling applied.
pub fn render_grid_with_cfg(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
) -> Result<Vec<u16>> {
    let pixmap = render_grid_pixmap(status, cells, lcd_cfg)?;
    Ok(pixmap_to_bgr565(&pixmap, soft_brightness))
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

/// Renders the 640x150 LCD grid to a PNG preview matching Silent PWM brightness scaling.
pub fn render_grid_png(
    status: &HudStatus,
    cells: &[CellView; 12],
    lcd_cfg: &LcdConfig,
    soft_brightness: f32,
) -> Result<Vec<u8>> {
    let mut pixmap = render_grid_pixmap(status, cells, lcd_cfg)?;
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

        for pos in [
            LcdStatusPosition::BottomLeft,
            LcdStatusPosition::BottomCenter,
            LcdStatusPosition::Top,
        ] {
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
}
