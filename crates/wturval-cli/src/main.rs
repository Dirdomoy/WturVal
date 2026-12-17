use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use wturval_core::config::AppConfig;
use wturval_core::device::{Button, SPACEMOUSE_ENTERPRISE};
use wturval_core::hid::{list_known_hid_devices, HidController, HidEvent};
use wturval_core::lcd::{
    encode_frame_packets, image_to_bgr565_stretched, list_known_usb_devices, LcdDevice,
};
use wturval_core::lcd_render::{cells_from_layer, hud_status_from_profile, render_grid};

#[derive(Parser)]
#[command(name = "wturval-cli", about = "Stage 1 CLI PoC for WturVal SpaceMouse driver")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List detected known SpaceMouse HID and USB interfaces
    Info,
    /// Live HID dump for 6DoF axes and all 31 buttons (auto-reconnects on unplug/sleep)
    HidDump {
        /// Also print raw hex for Motion reports (noisy)
        #[arg(long)]
        verbose_motion: bool,
        /// Show duplicate 0x03 bitmask reports and raw hex bytes
        #[arg(long)]
        raw: bool,
        /// Optional image to display and automatically restore on USB hot-plug (also enables LED + 100% HW brightness)
        #[arg(long)]
        lcd_image: Option<PathBuf>,
        /// Software brightness multiplier (0.0..=1.0) for Silent PWM when restoring --lcd-image
        #[arg(long, default_value_t = 1.0)]
        soft_brightness: f32,
    },
    /// Set LED output report (ReportID 0x04, mask 0..=3 or on/off)
    Led {
        /// Mask value: 0, 1, 2, 3, on, off
        state: String,
    },
    /// Set LCD hardware backlight brightness (0..=100) via HID Feature Report 0x11
    Brightness {
        /// Brightness percentage 0..=100
        percent: u8,
    },
    /// Stretch an image to 640x150 (no crop) and display it on the SpaceMouse Enterprise LCD
    LcdImage {
        /// Path to PNG/JPG image
        path: PathBuf,
        /// Optional hardware backlight level (0..=100)
        #[arg(long)]
        hw_brightness: Option<u8>,
        /// Software brightness multiplier (0.0..=1.0) for Silent PWM testing
        #[arg(long, default_value_t = 1.0)]
        soft_brightness: f32,
        /// Dry-run: encode and print packet/tile sizes without opening USB LCD
        #[arg(long)]
        dry_run: bool,
    },
    /// Interactive demo with two images (normal + Silent PWM brightness steps)
    LcdDemo {
        /// First image (displayed first at 100%)
        img1: PathBuf,
        /// Second image (color + Silent PWM brightness test)
        img2: PathBuf,
    },
    /// Render and display the 2x6 Stage 2 LCD UI grid for a starter profile
    LcdGridTest {
        /// Profile name (Plasticity, Nomad Sculpt, Blender, Godot, Desktop)
        #[arg(long, default_value = "Plasticity")]
        profile: String,
        /// Silent PWM software brightness multiplier (0.0..=1.0)
        #[arg(long, default_value_t = 0.5)]
        soft_brightness: f32,
        /// Dry-run: encode and print packet sizes without opening USB LCD
        #[arg(long)]
        dry_run: bool,
    },
}

fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn active_bits(mask: u32) -> Vec<u8> {
    (0..32)
        .filter(|bit| (mask & (1u32 << bit)) != 0)
        .map(|b| b as u8)
        .collect()
}

fn wait_enter(prompt: &str) -> Result<()> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(())
}

fn cmd_info() -> Result<()> {
    println!("=== Known HID devices ===");
    let hid_list = list_known_hid_devices()?;
    if hid_list.is_empty() {
        println!("(none found)");
    } else {
        for item in hid_list {
            println!("  {item}");
        }
    }

    println!("\n=== Known USB devices (nusb) ===");
    let usb_list = list_known_usb_devices()?;
    if usb_list.is_empty() {
        println!("(none found)");
    } else {
        for item in usb_list {
            println!("  {item}");
        }
    }
    Ok(())
}

fn restore_lcd_and_led(controller: &HidController, bitmap: &[u16]) {
    if let Err(e) = controller.set_led(0x01) {
        eprintln!("[LED] Failed to enable LED: {e}");
    }
    if let Err(e) = controller.set_lcd_brightness(100) {
        eprintln!("[LCD] Failed to set hardware brightness: {e}");
    }

    for attempt in 1..=5 {
        match LcdDevice::open(&SPACEMOUSE_ENTERPRISE).and_then(|lcd| lcd.send_bitmap(bitmap)) {
            Ok(sizes) => {
                println!(
                    "[LCD] Restored ({} packet(s), sizes={sizes:?}) on attempt {attempt}.",
                    sizes.len()
                );
                return;
            }
            Err(e) if attempt < 5 => {
                eprintln!("[LCD] Restore attempt {attempt}/5 waiting for MI_00 ({e})...");
                thread::sleep(Duration::from_millis(250));
            }
            Err(e) => {
                eprintln!("[LCD] Failed to restore after 5 attempts: {e}");
            }
        }
    }
}

fn cmd_hid_dump(
    verbose_motion: bool,
    show_raw: bool,
    lcd_image: Option<PathBuf>,
    soft_brightness: f32,
) -> Result<()> {
    let lcd_bitmap = match lcd_image {
        Some(ref path) => Some(image_to_bgr565_stretched(path, soft_brightness)?),
        None => None,
    };

    println!(
        "Starting HID dump for {} (Ctrl+C to stop)...",
        SPACEMOUSE_ENTERPRISE.name
    );
    let mut last_motion = (0i16, 0i16, 0i16, 0i16, 0i16, 0i16);
    let mut last_motion_print = Instant::now() - Duration::from_secs(1);

    loop {
        let controller = match HidController::open(&SPACEMOUSE_ENTERPRISE) {
            Ok(c) => {
                println!("[HID] Connected.");
                if let Some(ref bitmap) = lcd_bitmap {
                    restore_lcd_and_led(&c, bitmap);
                }
                c
            }
            Err(e) => {
                eprintln!("[HID] Waiting for device ({e})...");
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };

        loop {
            match controller.read_event_timeout(200) {
                Ok(None) => continue,
                Ok(Some(event)) => match event {
                    HidEvent::Motion {
                        tx,
                        ty,
                        tz,
                        rx,
                        ry,
                        rz,
                    } => {
                        let cur = (tx, ty, tz, rx, ry, rz);
                        let is_zero = cur == (0, 0, 0, 0, 0, 0);
                        let changed = cur != last_motion;
                        if changed && (verbose_motion || is_zero || last_motion_print.elapsed() >= Duration::from_millis(50)) {
                            println!(
                                "[6DoF] T=({tx:4}, {ty:4}, {tz:4})  R=({rx:4}, {ry:4}, {rz:4})"
                            );
                            last_motion = cur;
                            last_motion_print = Instant::now();
                        }
                    }
                    HidEvent::ButtonsMask { mask, raw } => {
                        if show_raw {
                            println!(
                                "[BTN 0x03] mask=0x{mask:08X} bits={:?} raw=[{}]",
                                active_bits(mask),
                                format_hex(&raw)
                            );
                        }
                    }
                    HidEvent::ButtonShort { codes, raw } => {
                        let names: Vec<String> = codes
                            .iter()
                            .map(|&c| match Button::from_enterprise_code(c) {
                                Some(b) => format!("{} (0x{c:02X})", b.name()),
                                None => format!("Unknown (0x{c:02X})"),
                            })
                            .collect();
                        if show_raw {
                            println!(
                                "[BTN 0x1C SHORT] buttons=[{}] raw=[{}]",
                                names.join(", "),
                                format_hex(&raw)
                            );
                        } else if !names.is_empty() {
                            println!("[BTN] {}", names.join(", "));
                        }
                    }
                    HidEvent::ButtonLong { codes, raw } => {
                        let names: Vec<String> = codes
                            .iter()
                            .map(|&c| match Button::from_enterprise_code(c) {
                                Some(b) => match b.long_press_label() {
                                    Some(lbl) => format!("{lbl} / {} (0x{c:02X})", b.name()),
                                    None => format!("{} (0x{c:02X})", b.name()),
                                },
                                None => format!("Unknown (0x{c:02X})"),
                            })
                            .collect();
                        if show_raw {
                            println!(
                                "[BTN 0x1D LONG ] buttons=[{}] raw=[{}]",
                                names.join(", "),
                                format_hex(&raw)
                            );
                        } else if !names.is_empty() {
                            println!("[BTN LONG] {}", names.join(", "));
                        }
                    }
                    HidEvent::Unknown { report_id, raw } => {
                        println!(
                            "[REPORT 0x{report_id:02X}] raw=[{}]",
                            format_hex(&raw)
                        );
                    }
                },
                Err(e) => {
                    eprintln!("[HID] Disconnected or read error: {e}. Reconnecting...");
                    thread::sleep(Duration::from_millis(500));
                    break;
                }
            }
        }
    }
}

fn cmd_led(state: &str) -> Result<()> {
    let mask = match state.to_ascii_lowercase().as_str() {
        "on" => 0x01,
        "off" => 0x00,
        other => other
            .parse::<u8>()
            .with_context(|| format!("invalid LED mask '{other}' (use 0..=3, on, off)"))?,
    };
    let hid = HidController::open(&SPACEMOUSE_ENTERPRISE)?;
    hid.set_led(mask)?;
    println!("LED report 0x04 sent with mask 0x{mask:02X}");
    Ok(())
}

fn cmd_brightness(percent: u8) -> Result<()> {
    let hid = HidController::open(&SPACEMOUSE_ENTERPRISE)?;
    let clamped = percent.min(100);
    hid.set_lcd_brightness(clamped)?;
    println!("LCD hardware brightness set to {clamped}%");
    Ok(())
}

fn send_image(
    path: &Path,
    hw_brightness: Option<u8>,
    soft_brightness: f32,
    dry_run: bool,
) -> Result<()> {
    let bitmap = image_to_bgr565_stretched(path, soft_brightness)?;
    if dry_run {
        let packets = encode_frame_packets(&bitmap)?;
        let sizes: Vec<usize> = packets.iter().map(|p| p.len()).collect();
        println!(
            "[DRY-RUN] {} (soft={:.2}): {} packet(s), sizes={:?}",
            path.display(),
            soft_brightness,
            sizes.len(),
            sizes
        );
        return Ok(());
    }

    if let Some(hw) = hw_brightness {
        let hid = HidController::open(&SPACEMOUSE_ENTERPRISE)?;
        hid.set_lcd_brightness(hw.min(100))?;
    }

    let lcd = LcdDevice::open(&SPACEMOUSE_ENTERPRISE)?;
    let sizes = lcd.send_bitmap(&bitmap)?;
    println!(
        "Sent {} (hw={:?}, soft={:.2}) in {} packet(s), sizes={:?}",
        path.display(),
        hw_brightness,
        soft_brightness,
        sizes.len(),
        sizes
    );
    Ok(())
}

fn cmd_lcd_demo(img1: &Path, img2: &Path) -> Result<()> {
    let hid = HidController::open(&SPACEMOUSE_ENTERPRISE)?;
    let lcd = LcdDevice::open(&SPACEMOUSE_ENTERPRISE)?;

    let bmp1 = image_to_bgr565_stretched(img1, 1.0)?;
    hid.set_lcd_brightness(100)?;
    let s1 = lcd.send_bitmap(&bmp1)?;
    println!("[1/5] Showing {} at HW=100%, Soft=100% ({} packets)", img1.display(), s1.len());

    wait_enter("Press Enter to switch to image 2 (color + brightness test at 100%)...")?;

    let bmp2_100 = image_to_bgr565_stretched(img2, 1.0)?;
    hid.set_lcd_brightness(100)?;
    let s2 = lcd.send_bitmap(&bmp2_100)?;
    println!("[2/5] Showing {} at HW=100%, Soft=100% ({} packets)", img2.display(), s2.len());

    wait_enter("Press Enter for Silent PWM step: HW=100%, Soft=50%...")?;

    let bmp2_50 = image_to_bgr565_stretched(img2, 0.5)?;
    let s3 = lcd.send_bitmap(&bmp2_50)?;
    println!("[3/5] Showing {} at HW=100%, Soft=50% ({} packets)", img2.display(), s3.len());

    wait_enter("Press Enter for Silent PWM step: HW=100%, Soft=25%...")?;

    let bmp2_25 = image_to_bgr565_stretched(img2, 0.25)?;
    let s4 = lcd.send_bitmap(&bmp2_25)?;
    println!("[4/5] Showing {} at HW=100%, Soft=25% ({} packets)", img2.display(), s4.len());

    wait_enter("Press Enter to test backlight OFF (HW=0%) and then restore HW=100%...")?;
    hid.set_lcd_brightness(0)?;
    wait_enter("[5/5] Backlight OFF (0%). Press Enter to restore HW=100% and finish...")?;
    hid.set_lcd_brightness(100)?;
    Ok(())
}

fn cmd_lcd_grid_test(profile_name: &str, soft_brightness: f32, dry_run: bool) -> Result<()> {
    let cfg = AppConfig::default_starter();
    let needle = profile_name.to_ascii_lowercase();
    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.name.to_ascii_lowercase() == needle)
        .unwrap_or_else(|| cfg.match_profile(Some(profile_name)));
    let layer = profile
        .layers
        .first()
        .context("profile has no layers")?;
    let status = hud_status_from_profile(profile, 0, true);
    let cells = cells_from_layer(layer);
    let bitmap = render_grid(&status, &cells, soft_brightness)?;

    if dry_run {
        let packets = encode_frame_packets(&bitmap)?;
        let sizes: Vec<usize> = packets.iter().map(|p| p.len()).collect();
        println!(
            "[DRY-RUN] Grid '{}' (soft={:.2}): {} packet(s), sizes={:?}",
            profile.name,
            soft_brightness,
            sizes.len(),
            sizes
        );
        return Ok(());
    }

    let hid = HidController::open(&SPACEMOUSE_ENTERPRISE)?;
    hid.set_led(0x01)?;
    hid.set_lcd_brightness(100)?;
    let lcd = LcdDevice::open(&SPACEMOUSE_ENTERPRISE)?;
    let sizes = lcd.send_bitmap(&bitmap)?;
    println!(
        "Sent 2x6 grid '{}' (HW=100%, soft={:.2}) in {} packet(s), sizes={:?}",
        profile.name,
        soft_brightness,
        sizes.len(),
        sizes
    );
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Info => cmd_info(),
        Commands::HidDump {
            verbose_motion,
            raw,
            lcd_image,
            soft_brightness,
        } => cmd_hid_dump(verbose_motion, raw, lcd_image, soft_brightness),
        Commands::Led { state } => cmd_led(&state),
        Commands::Brightness { percent } => cmd_brightness(percent),
        Commands::LcdImage {
            path,
            hw_brightness,
            soft_brightness,
            dry_run,
        } => send_image(&path, hw_brightness, soft_brightness, dry_run),
        Commands::LcdDemo { img1, img2 } => cmd_lcd_demo(&img1, &img2),
        Commands::LcdGridTest {
            profile,
            soft_brightness,
            dry_run,
        } => cmd_lcd_grid_test(&profile, soft_brightness, dry_run),
    }
}
