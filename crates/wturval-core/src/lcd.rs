use std::path::Path;

use anyhow::{Context, Result};
use futures_lite::future::block_on;
use image::imageops::FilterType;
use miniz_oxide::deflate::core::{
    compress_to_output, create_comp_flags_from_zip_params, CompressorOxide, TDEFLFlush,
    TDEFLStatus,
};
use nusb::Interface;

use crate::device::{find_profile, DeviceProfile};

pub const LCD_WIDTH: usize = 640;
pub const LCD_HEIGHT: usize = 150;
pub const LCD_PIXEL_COUNT: usize = LCD_WIDTH * LCD_HEIGHT;
pub const LCD_BITMAP_BYTES: usize = LCD_PIXEL_COUNT * 2;
pub const HEADER_SIZE: usize = 512;
pub const MAX_COMPRESSED_SIZE: usize = 65_535;
pub const EFFECT_CUT: u8 = 0x11;
pub const EFFECT_PARTIAL: u8 = 0x18;

const TILE_CANDIDATES: &[usize] = &[2, 3, 4, 6, 8, 10, 15];

#[inline]
pub fn rgb_to_bgr565(r: u8, g: u8, b: u8) -> u16 {
    (((b as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((r as u16) >> 3)
}

#[inline]
pub fn scale_rgb_to_bgr565(r: u8, g: u8, b: u8, soft_brightness: f32) -> u16 {
    let scale = soft_brightness.clamp(0.0, 1.0);
    let sr = ((r as f32) * scale).round().clamp(0.0, 255.0) as u8;
    let sg = ((g as f32) * scale).round().clamp(0.0, 255.0) as u8;
    let sb = ((b as f32) * scale).round().clamp(0.0, 255.0) as u8;
    rgb_to_bgr565(sr, sg, sb)
}

/// Lazy frame-by-frame GIF decoder that scales each frame to 640x150 and loops on EOF
/// with constant memory usage regardless of GIF length.
pub struct GifFrameStream {
    path: std::path::PathBuf,
    frames: image::Frames<'static>,
}

impl GifFrameStream {
    pub fn open(path: &Path) -> Result<Self> {
        let frames = open_gif_frames(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            frames,
        })
    }

    pub fn next_frame(&mut self, soft_brightness: f32) -> Result<(Vec<u16>, std::time::Duration)> {
        let frame = match self.frames.next() {
            Some(Ok(f)) => f,
            Some(Err(e)) => return Err(anyhow::anyhow!("GIF frame decode error: {e}")),
            None => {
                self.frames = open_gif_frames(&self.path)?;
                self.frames
                    .next()
                    .context("GIF contains no frames")?
                    .context("GIF frame decode error")?
            }
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = num.checked_div(den).map(|ms| ms.max(16)).unwrap_or(100);
        let rgba = frame.into_buffer();
        let resized = image::imageops::resize(
            &rgba,
            LCD_WIDTH as u32,
            LCD_HEIGHT as u32,
            FilterType::Triangle,
        );
        let mut out = Vec::with_capacity(LCD_PIXEL_COUNT);
        for px in resized.pixels() {
            let a = (px[3] as f32) / 255.0;
            let r = ((px[0] as f32) * a).round() as u8;
            let g = ((px[1] as f32) * a).round() as u8;
            let b = ((px[2] as f32) * a).round() as u8;
            out.push(scale_rgb_to_bgr565(r, g, b, soft_brightness));
        }
        Ok((out, std::time::Duration::from_millis(delay_ms as u64)))
    }
}

fn open_gif_frames(path: &Path) -> Result<image::Frames<'static>> {
    use image::AnimationDecoder;
    let file = std::fs::File::open(path)
        .with_context(|| format!("failed to open GIF {}", path.display()))?;
    let reader = std::io::BufReader::new(file);
    let decoder = image::codecs::gif::GifDecoder::new(reader)
        .with_context(|| format!("failed to decode GIF header {}", path.display()))?;
    Ok(decoder.into_frames())
}

/// Converts a raw RGB24 640x150 frame into a BGR565 buffer with Silent PWM brightness scaling.
/// Short input buffers are safely zero-padded; extra trailing bytes are ignored.
pub fn rgb24_to_bgr565(rgb: &[u8], soft_brightness: f32) -> Vec<u16> {
    let mut out = Vec::with_capacity(LCD_PIXEL_COUNT);
    for px in rgb.as_chunks::<3>().0.iter().take(LCD_PIXEL_COUNT) {
        out.push(scale_rgb_to_bgr565(px[0], px[1], px[2], soft_brightness));
    }
    out.resize(LCD_PIXEL_COUNT, 0);
    out
}

/// Loads an image, stretches it to 640x150 without cropping, applies software brightness
/// (for Silent PWM), and returns a BGR565 pixel buffer.
pub fn image_to_bgr565_stretched(path: &Path, soft_brightness: f32) -> Result<Vec<u16>> {
    let img = image::open(path)
        .with_context(|| format!("failed to open image {}", path.display()))?;
    let resized = img
        .resize_exact(LCD_WIDTH as u32, LCD_HEIGHT as u32, FilterType::Lanczos3)
        .to_rgb8();

    let mut out = Vec::with_capacity(LCD_PIXEL_COUNT);
    for px in resized.pixels() {
        out.push(scale_rgb_to_bgr565(px[0], px[1], px[2], soft_brightness));
    }
    Ok(out)
}

/// Compresses bytes using raw deflate with fixed Huffman blocks (`Z_FIXED`, window_bits = -15),
/// matching SpaceLCD's `deflateInit2(&stream, -1, Z_DEFLATED, -15, 9, Z_FIXED)`.
pub fn compress_fixed_raw_deflate(input: &[u8]) -> Result<Vec<u8>> {
    // level = 6 (Z_DEFAULT_COMPRESSION = -1), window_bits = -15 (raw deflate), strategy = 4 (Z_FIXED)
    let flags = create_comp_flags_from_zip_params(6, -15, 4);
    let mut compressor = CompressorOxide::new(flags);
    let mut output = Vec::with_capacity(input.len() / 2 + 64);

    let (status, consumed) = compress_to_output(&mut compressor, input, TDEFLFlush::Finish, |bytes| {
        output.extend_from_slice(bytes);
        true
    });

    if status != TDEFLStatus::Done || consumed != input.len() {
        anyhow::bail!(
            "raw deflate compression failed: status={:?}, consumed={}/{}",
            status,
            consumed,
            input.len()
        );
    }

    Ok(output)
}

pub fn build_packet(compressed: &[u8], effect: u8) -> Result<Vec<u8>> {
    if compressed.len() > MAX_COMPRESSED_SIZE {
        anyhow::bail!(
            "compressed payload {} exceeds 16-bit header limit {}",
            compressed.len(),
            MAX_COMPRESSED_SIZE
        );
    }

    let len = compressed.len();
    let mut packet = vec![0u8; HEADER_SIZE + len];
    packet[0] = effect;
    packet[1] = 0x0f;
    packet[2] = (len & 0xff) as u8;
    packet[3] = ((len >> 8) & 0xff) as u8;

    if effect == EFFECT_PARTIAL {
        packet[12] = 0x00;
        packet[13] = 0x00;
        packet[14] = 0x00;
        packet[15] = 0x0f;
    } else {
        packet[12] = 0x00;
        packet[13] = 0x3f;
        packet[14] = 0x01;
        packet[15] = 0xef;
    }

    packet[HEADER_SIZE..].copy_from_slice(compressed);
    Ok(packet)
}

fn bitmap_to_le_bytes(bitmap: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(bitmap.len() * 2);
    for &px in bitmap {
        bytes.extend_from_slice(&px.to_le_bytes());
    }
    bytes
}

/// Encodes a 640x150 BGR565 bitmap into one FULL packet (`0x11`) or, when compressed payload
/// exceeds 65,535 bytes, a black `0x11` clear frame followed by horizontal `0x18` PARTIAL tiles.
pub fn encode_frame_packets(bitmap: &[u16]) -> Result<Vec<Vec<u8>>> {
    if bitmap.len() != LCD_PIXEL_COUNT {
        anyhow::bail!(
            "expected {} pixels for 640x150 LCD, got {}",
            LCD_PIXEL_COUNT,
            bitmap.len()
        );
    }

    let raw_bytes = bitmap_to_le_bytes(bitmap);
    let compressed = compress_fixed_raw_deflate(&raw_bytes)?;
    if compressed.len() <= MAX_COMPRESSED_SIZE {
        return Ok(vec![build_packet(&compressed, EFFECT_CUT)?]);
    }

    // Clear screen first with 0x11 so 0x0000 black pixels inside partial tiles do not leave ghosts.
    let black_bytes = vec![0u8; LCD_BITMAP_BYTES];
    let black_compressed = compress_fixed_raw_deflate(&black_bytes)?;
    let clear_packet = build_packet(&black_compressed, EFFECT_CUT)?;

    for &num_tiles in TILE_CANDIDATES {
        let mut packets = Vec::with_capacity(1 + num_tiles);
        packets.push(clear_packet.clone());

        let base_h = LCD_HEIGHT / num_tiles;
        let rem = LCD_HEIGHT % num_tiles;
        let mut y_start = 0usize;
        let mut tile_buf = vec![0u8; LCD_BITMAP_BYTES];
        let mut all_fit = true;

        for t in 0..num_tiles {
            tile_buf.fill(0);
            let h = base_h + usize::from(t < rem);
            let y_end = y_start + h;
            let byte_start = y_start * LCD_WIDTH * 2;
            let byte_end = y_end * LCD_WIDTH * 2;
            tile_buf[byte_start..byte_end].copy_from_slice(&raw_bytes[byte_start..byte_end]);

            let tile_compressed = compress_fixed_raw_deflate(&tile_buf)?;
            if tile_compressed.len() > MAX_COMPRESSED_SIZE {
                all_fit = false;
                break;
            }
            packets.push(build_packet(&tile_compressed, EFFECT_PARTIAL)?);
            y_start = y_end;
        }

        if all_fit {
            return Ok(packets);
        }
    }

    anyhow::bail!("image could not fit within 65535 bytes per tile even with max tile split")
}

pub struct LcdDevice {
    interface: Interface,
    bulk_out_ep: u8,
}

impl LcdDevice {
    pub fn open(profile: &'static DeviceProfile) -> Result<Self> {
        let spec = profile
            .lcd
            .context("device profile has no LCD specification")?;
        let devices = nusb::list_devices().context("failed to enumerate USB devices")?;
        let dev_info = devices
            .into_iter()
            .find(|d| d.vendor_id() == profile.id.vid && d.product_id() == profile.id.pid)
            .with_context(|| {
                format!(
                    "{} (VID {:04X} PID {:04X}) not found on USB bus",
                    profile.name, profile.id.vid, profile.id.pid
                )
            })?;

        let device = dev_info
            .open()
            .context("failed to open USB device (make sure 3DxWare is stopped so it does not hold MI_00)")?;
        let interface = device
            .claim_interface(spec.interface_number)
            .with_context(|| {
                format!(
                    "failed to claim LCD USB interface {} (stop 3DxWare / 3DxVirtualLCD first)",
                    spec.interface_number
                )
            })?;

        Ok(Self {
            interface,
            bulk_out_ep: spec.bulk_out_ep,
        })
    }

    pub fn send_bitmap(&self, bitmap: &[u16]) -> Result<Vec<usize>> {
        let packets = encode_frame_packets(bitmap)?;
        let mut sizes = Vec::with_capacity(packets.len());
        for packet in packets {
            let len = packet.len();
            block_on(self.interface.bulk_out(self.bulk_out_ep, packet))
                .into_result()
                .context("USB bulk_out transfer to LCD failed")?;
            // Terminate exact USB Full-Speed bulk multiples (64 B) with a ZLP so the LCD MCU
            // never merges the next frame's 512-byte header into the previous transfer.
            if len > 0 && len % 64 == 0 {
                block_on(self.interface.bulk_out(self.bulk_out_ep, Vec::new()))
                    .into_result()
                    .context("USB bulk_out ZLP terminator to LCD failed")?;
            }
            sizes.push(len);
        }
        Ok(sizes)
    }
}

pub fn list_known_usb_devices() -> Result<Vec<String>> {
    let devices = nusb::list_devices().context("failed to enumerate USB devices")?;
    let mut out = Vec::new();
    for d in devices {
        if let Some(profile) = find_profile(d.vendor_id(), d.product_id()) {
            let ifaces: Vec<String> = d
                .interfaces()
                .map(|i| {
                    format!(
                        "MI_{:02}(class=0x{:02X})",
                        i.interface_number(),
                        i.class()
                    )
                })
                .collect();
            out.push(format!(
                "{} | VID={:04X} PID={:04X} Bus={} Addr={} Interfaces=[{}]",
                profile.name,
                d.vendor_id(),
                d.product_id(),
                d.bus_number(),
                d.device_address(),
                ifaces.join(", ")
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bgr565_channels() {
        assert_eq!(rgb_to_bgr565(255, 0, 0), 0x001F); // Red in low bits 0..4
        assert_eq!(rgb_to_bgr565(0, 255, 0), 0x07E0); // Green in bits 5..10
        assert_eq!(rgb_to_bgr565(0, 0, 255), 0xF800); // Blue in high bits 11..15
        assert_eq!(rgb_to_bgr565(255, 255, 255), 0xFFFF);
        assert_eq!(rgb_to_bgr565(0, 0, 0), 0x0000);
    }

    #[test]
    fn test_fixed_deflate_matches_spacelcd() {
        let zero = compress_fixed_raw_deflate(&[0x00]).unwrap();
        assert_eq!(zero, vec![0x63, 0x00, 0x00]);

        let hello = compress_fixed_raw_deflate(b"Hello").unwrap();
        assert_eq!(hello, vec![0xf3, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00]);
    }

    #[test]
    fn test_header_full_and_partial() {
        let payload = [0xAA, 0xBB, 0xCC];
        let full = build_packet(&payload, EFFECT_CUT).unwrap();
        assert_eq!(full.len(), 515);
        assert_eq!(&full[0..4], &[0x11, 0x0f, 0x03, 0x00]);
        assert_eq!(&full[12..16], &[0x00, 0x3f, 0x01, 0xef]);
        assert_eq!(&full[512..], &payload);

        let partial = build_packet(&payload, EFFECT_PARTIAL).unwrap();
        assert_eq!(&partial[0..4], &[0x18, 0x0f, 0x03, 0x00]);
        assert_eq!(&partial[12..16], &[0x00, 0x00, 0x00, 0x0f]);
        assert_eq!(&partial[512..], &payload);
    }

    #[test]
    fn test_tiling_splits_large_frame() {
        // Pseudo-random noisy pixels that exceed 65,535 bytes when compressed as one frame.
        let mut bitmap = Vec::with_capacity(LCD_PIXEL_COUNT);
        let mut state: u32 = 0x1234_5678;
        for _ in 0..LCD_PIXEL_COUNT {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let px = ((state >> 16) as u16) | 1; // avoid 0x0000
            bitmap.push(px);
        }

        let packets = encode_frame_packets(&bitmap).unwrap();
        assert!(packets.len() > 2, "expected clear frame + multiple tiles");
        assert_eq!(packets[0][0], EFFECT_CUT);
        for pkt in &packets[1..] {
            assert_eq!(pkt[0], EFFECT_PARTIAL);
            assert!(pkt.len() <= HEADER_SIZE + MAX_COMPRESSED_SIZE);
        }
    }

    #[test]
    fn test_soft_brightness_scales_pixels() {
        assert_eq!(scale_rgb_to_bgr565(255, 255, 255, 1.0), 0xFFFF);
        assert_eq!(scale_rgb_to_bgr565(255, 255, 255, 0.0), 0x0000);
        // 50% of 255 -> ~128 -> R/B 5-bit=16 (0x10), G 6-bit=32 (0x20)
        assert_eq!(
            scale_rgb_to_bgr565(255, 255, 255, 0.5),
            rgb_to_bgr565(128, 128, 128)
        );
        // Clamping beyond [0.0, 1.0]
        assert_eq!(scale_rgb_to_bgr565(200, 100, 50, 2.0), rgb_to_bgr565(200, 100, 50));
        assert_eq!(scale_rgb_to_bgr565(200, 100, 50, -0.5), 0x0000);
    }
}
