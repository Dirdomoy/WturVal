use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use wturval_core::config::AppConfig;
use wturval_core::device::Button;
use wturval_core::lcd_render::{
    cells_from_slice, hud_status_from_profile, render_grid_png_at, render_now_playing_png,
    MediaPlaybackState, NowPlayingView,
};

const DAEMON_IPC_ADDR: &str = "127.0.0.1:38413";

#[derive(Debug, Clone, Serialize)]
pub struct ConfigPayload {
    pub path: String,
    pub config: AppConfig,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveResult {
    pub saved: bool,
    pub daemon_reloaded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DaemonStatus {
    pub hid_connected: bool,
    pub lcd_connected: bool,
    pub active_process: Option<String>,
    pub profile_name: String,
    pub layer_name: String,
    pub layer_index: usize,
    #[serde(default)]
    pub global_overlay_layer: Option<usize>,
    #[serde(default)]
    pub lcd_mode: String,
    pub lock_rotation: bool,
    pub lock_translation: bool,
    pub dominant_axis: bool,
    pub led_on: bool,
    pub soft_brightness: f32,
    pub idle_phase: String,
    pub last_axes: [f32; 6],
    #[serde(default)]
    pub pressed_buttons: Vec<String>,
    #[serde(default)]
    pub hid_gap_avg_ms: f32,
    #[serde(default)]
    pub hid_gap_max_ms: f32,
    #[serde(default)]
    pub hid_burst_max: u16,
    #[serde(default)]
    pub lcd_send_ms: f32,
    #[serde(default)]
    pub lcd_packet_bytes: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ButtonMeta {
    pub id: String,
    pub name: String,
    pub long_press_label: Option<String>,
    pub function_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IntegrationStatus {
    pub id: String,
    pub name: String,
    pub detected: bool,
    pub installed: bool,
    pub target_path: Option<String>,
    pub artifact_ready: bool,
    pub details: String,
    pub projects: Vec<String>,
}

fn default_config_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("WturVal").join("config.toml");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("wturval")
            .join("config.toml");
    }
    PathBuf::from("wturval-config.toml")
}

fn http_local_request(method: &str, path: &str, body: Option<&str>, timeout_ms: u64) -> Option<String> {
    let addr: SocketAddr = DAEMON_IPC_ADDR.parse().ok()?;
    let timeout = Duration::from_millis(timeout_ms);
    let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let payload = body.unwrap_or("");
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {DAEMON_IPC_ADDR}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {DAEMON_IPC_ADDR}\r\nConnection: close\r\n\r\n"
        )
    };
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::with_capacity(2048);
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8(raw).ok()?;
    let (headers, resp_body) = text.split_once("\r\n\r\n")?;
    let status_line = headers.lines().next()?;
    if !status_line.contains(" 200 ") {
        return None;
    }
    Some(resp_body.to_string())
}

fn button_id(btn: Button) -> String {
    serde_json::to_value(btn)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| btn.name().to_ascii_lowercase())
}

fn build_button_catalog() -> Vec<ButtonMeta> {
    Button::ALL
        .iter()
        .enumerate()
        .map(|(idx, &btn)| ButtonMeta {
            id: button_id(btn),
            name: btn.name().to_string(),
            long_press_label: btn.long_press_label().map(str::to_string),
            function_index: if idx < 12 { Some(idx) } else { None },
        })
        .collect()
}

fn repo_root_hint() -> Option<PathBuf> {
    // Walk up from executable or cwd to locate WturVal workspace root in dev builds.
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            starts.push(p.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    for start in starts {
        for anc in start.ancestors() {
            if anc.join("plugins").is_dir() && anc.join("crates").is_dir() {
                return Some(anc.to_path_buf());
            }
            if anc.join("target").join("release").join("siappdll.dll").is_file() {
                return Some(anc.to_path_buf());
            }
        }
    }
    None
}

fn drive_mirror_plugins_hint() -> Option<PathBuf> {
    let p = PathBuf::from(r"g:\AI\Antigravity Projects\Software Development\WturVal\plugins");
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn find_dll_artifact(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join(name);
            if direct.is_file() {
                return Some(direct);
            }
        }
    }
    if let Some(root) = repo_root_hint() {
        for profile in ["release", "debug"] {
            let p = root.join("target").join(profile).join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn find_plugin_dir(rel: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("plugins").join(rel);
            if bundled.exists() {
                return Some(bundled);
            }
        }
    }
    if let Some(root) = repo_root_hint() {
        let p = root.join("plugins").join(rel);
        if p.exists() {
            return Some(p);
        }
    }
    if let Some(mirror) = drive_mirror_plugins_hint() {
        let p = mirror.join(rel);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn parse_godot_projects_cfg(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let path = inner.replace("://", ":/");
            if !path.is_empty() && !path.eq_ignore_ascii_case("general") {
                out.push(path);
            }
        }
    }
    out
}

fn patch_godot_project_enabled(content: &str, plugin_cfg: &str) -> String {
    let quoted = format!("\"{plugin_cfg}\"");
    if content.contains(&quoted) {
        return content.to_string();
    }

    let mut lines: Vec<String> = content.lines().map(str::to_string).collect();
    let mut in_plugins = false;
    let mut plugins_header_idx = None;
    let mut enabled_idx = None;

    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_plugins = t == "[editor_plugins]";
            if in_plugins {
                plugins_header_idx = Some(i);
            }
            continue;
        }
        if in_plugins && t.starts_with("enabled=") {
            enabled_idx = Some(i);
            break;
        }
    }

    if let Some(idx) = enabled_idx {
        if let Some(close_pos) = lines[idx].rfind(')') {
            let before = &lines[idx][..close_pos];
            let needs_comma = before.contains('"');
            let sep = if needs_comma { ", " } else { "" };
            lines[idx] = format!("{before}{sep}{quoted}{}", &lines[idx][close_pos..]);
        } else {
            lines[idx] = format!("enabled=PackedStringArray({quoted})");
        }
    } else if let Some(h_idx) = plugins_header_idx {
        lines.insert(h_idx + 1, format!("enabled=PackedStringArray({quoted})"));
    } else {
        if !lines.is_empty() && !lines.last().unwrap().is_empty() {
            lines.push(String::new());
        }
        lines.push("[editor_plugins]".to_string());
        lines.push(format!("enabled=PackedStringArray({quoted})"));
    }

    let mut result = lines.join("\n");
    if content.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn detect_blender_addons_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let root = PathBuf::from(appdata).join("Blender Foundation").join("Blender");
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    out.push(entry.path().join("scripts").join("addons"));
                }
            }
        }
    }
    out.sort();
    out.reverse();
    out
}

fn detect_plasticity_app_dir() -> Option<PathBuf> {
    let root = PathBuf::from(r"C:\Program Files\Plasticity");
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("app-"))
        })
        .collect();
    dirs.sort();
    dirs.pop()
}

fn detect_nomad_dir() -> Option<PathBuf> {
    let p = PathBuf::from(r"C:\Program Files\Nomad Sculpt");
    p.is_dir().then_some(p)
}

fn find_daemon_binary() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "wturval-daemon.exe"
    } else {
        "wturval-daemon"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(exe_name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    if let Some(root) = repo_root_hint() {
        for profile in ["release", "debug"] {
            let p = root.join("target").join(profile).join(exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[tauri::command]
async fn load_config() -> Result<ConfigPayload, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let path = default_config_path();
        let config = AppConfig::load_or_create(&path).map_err(|e| format!("{e:#}"))?;
        Ok(ConfigPayload {
            path: path.to_string_lossy().to_string(),
            config,
        })
    })
    .await
    .map_err(|e| format!("{e}"))?
}

#[tauri::command]
async fn save_config(config: AppConfig) -> Result<SaveResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = default_config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{e}"))?;
        }
        let toml_text = config.to_toml_string().map_err(|e| format!("{e:#}"))?;
        fs::write(&path, toml_text).map_err(|e| format!("{e}"))?;
        let reloaded = http_local_request("POST", "/config/reload", Some("{}"), 250).is_some();
        Ok(SaveResult {
            saved: true,
            daemon_reloaded: reloaded,
        })
    })
    .await
    .map_err(|e| format!("{e}"))?
}

#[tauri::command]
async fn get_daemon_status() -> Option<DaemonStatus> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = http_local_request("GET", "/status", None, 200)?;
        serde_json::from_str::<DaemonStatus>(&body).ok()
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn daemon_control(action: String, value: Option<f32>, mode: Option<String>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let payload = serde_json::json!({
            "action": action,
            "value": value,
            "mode": mode,
        })
        .to_string();
        Ok(http_local_request("POST", "/control", Some(&payload), 250).is_some())
    })
    .await
    .map_err(|e| format!("{e}"))?
}

fn spawn_daemon_if_not_running() -> Result<bool, String> {
    if http_local_request("GET", "/status", None, 150).is_some() {
        return Ok(false);
    }
    let exe = find_daemon_binary().ok_or_else(|| {
        "Не найден wturval-daemon.exe. Соберите его: cargo build --release -p wturval-daemon"
            .to_string()
    })?;
    let mut cmd = std::process::Command::new(&exe);
    #[cfg(windows)]
    let spawned = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB);
        cmd.spawn().or_else(|_| {
            let mut fallback = std::process::Command::new(&exe);
            fallback.creation_flags(CREATE_NO_WINDOW);
            fallback.spawn()
        })
    };
    #[cfg(not(windows))]
    let spawned = cmd.spawn();
    spawned.map_err(|e| format!("Не удалось запустить {}: {e}", exe.display()))?;
    Ok(true)
}

#[tauri::command]
async fn start_daemon() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        if !spawn_daemon_if_not_running()? {
            return Ok("Демон уже запущен".to_string());
        }

        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(150));
            if http_local_request("GET", "/status", None, 150).is_some() {
                return Ok("Демон запущен".to_string());
            }
        }
        Ok("Команда запуска отправлена (ожидаем готовности IPC)".to_string())
    })
    .await
    .map_err(|e| format!("{e}"))?
}

fn stop_daemon_sync() -> bool {
    let payload = r#"{"action":"shutdown"}"#;
    let sent = http_local_request("POST", "/control", Some(payload), 250).is_some();
    if sent {
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(50));
            if http_local_request("GET", "/status", None, 100).is_none() {
                break;
            }
        }
    }
    sent
}

#[tauri::command]
async fn stop_daemon() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(stop_daemon_sync)
        .await
        .map_err(|e| format!("{e}"))
}

#[tauri::command]
async fn pick_screensaver_files() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter(
                "Медиа (JPG, PNG, GIF, Видео)",
                &["jpg", "jpeg", "png", "gif", "mp4", "webm", "mkv", "mov", "avi"],
            )
            .pick_files()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
async fn pick_screensaver_folder() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .pick_folder()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_cell_icon() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Иконки (PNG, SVG)", &["png", "svg"])
            .pick_file()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn read_icon_data_url(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = fs::read(&path).ok()?;
        if bytes.len() > 2 * 1024 * 1024 {
            return None;
        }
        let mime = if Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        {
            "image/svg+xml"
        } else {
            "image/png"
        };
        Some(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn render_lcd_preview(
    profile_idx: usize,
    layer_idx: usize,
    config: AppConfig,
    mode: Option<String>,
    phase: Option<f32>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ph = phase.unwrap_or(0.0);
        let soft = config.lcd.soft_brightness;
        if mode.as_deref() == Some("media") {
            let payload = serde_json::json!({ "soft_brightness": soft }).to_string();
            if let Some(body) = http_local_request("POST", "/preview/media", Some(&payload), 200) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                    if let Some(b64) = val.get("png_b64").and_then(|v| v.as_str()) {
                        return Ok(format!("data:image/png;base64,{b64}"));
                    }
                }
            }
            let mut bars = [0.0f32; 24];
            for (i, b) in bars.iter_mut().enumerate() {
                let s1 = (ph * 1.4 + (i as f32) * 0.45).sin() * 0.5 + 0.5;
                let s2 = (ph * 0.8 - (i as f32) * 0.22).cos() * 0.5 + 0.5;
                *b = (0.18 + 0.72 * s1 * s2).clamp(0.0, 1.0);
            }
            let demo = NowPlayingView {
                title: "WturVal — Media Preview".to_string(),
                artist: "SMTC + WASAPI Loopback".to_string(),
                album: "Admiralty v7".to_string(),
                status: MediaPlaybackState::Playing,
                position_ms: 71_000,
                duration_ms: 287_000,
                cover_rgba: None,
                bars,
                has_audio_signal: true,
            };
            let png = render_now_playing_png(&demo, soft).map_err(|e| format!("{e:#}"))?;
            return Ok(format!("data:image/png;base64,{}", BASE64.encode(png)));
        }

        if config.profiles.is_empty() {
            return Err("В конфиге нет ни одного профиля".to_string());
        }
        let p_idx = profile_idx.min(config.profiles.len() - 1);
        let profile = &config.profiles[p_idx];
        let l_idx = layer_idx.min(profile.layers.len().saturating_sub(1));
        if profile.layers.is_empty() {
            return Err("В профиле нет ни одного слоя".to_string());
        }

        let mut status = hud_status_from_profile(profile, l_idx, true);
        let eff_axis = config.resolve_axis_config(p_idx);
        status.lock_rotation = eff_axis.lock_rotation;
        status.lock_translation = eff_axis.lock_translation;
        status.dominant_axis = eff_axis.dominant_axis;
        status.speed_label = format!("{:.1}x", eff_axis.global_speed);
        let resolved_cells = config.resolve_lcd_cells(p_idx, l_idx, None);
        let cells = cells_from_slice(&resolved_cells);
        let png = render_grid_png_at(&status, &cells, &config.lcd, soft, ph)
            .map_err(|e| format!("{e:#}"))?;
        Ok(format!("data:image/png;base64,{}", BASE64.encode(png)))
    })
    .await
    .map_err(|e| format!("{e}"))?
}

#[tauri::command]
fn list_button_catalog() -> Vec<ButtonMeta> {
    build_button_catalog()
}

#[tauri::command]
async fn inspect_integrations() -> Vec<IntegrationStatus> {
    tauri::async_runtime::spawn_blocking(inspect_integrations_sync)
        .await
        .unwrap_or_default()
}

fn inspect_integrations_sync() -> Vec<IntegrationStatus> {
    // 1. Blender
    let blender_dirs = detect_blender_addons_dirs();
    let blender_target = blender_dirs.first().cloned();
    let blender_installed = blender_dirs
        .iter()
        .any(|d| d.join("wturval_spacemouse").is_dir());
    let blender_artifact = find_plugin_dir("blender/wturval_spacemouse.zip")
        .or_else(|| find_plugin_dir("blender/wturval_spacemouse"));

    // 2. Godot
    let godot_projects: Vec<String> = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("Godot").join("projects.cfg"))
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_godot_projects_cfg(&s))
        .unwrap_or_default()
        .into_iter()
        .filter(|p| Path::new(p).is_dir())
        .collect();
    let godot_installed = godot_projects
        .iter()
        .any(|p| Path::new(p).join("addons/wturval_spacemouse/plugin.cfg").is_file());
    let godot_artifact = find_plugin_dir("godot/addons/wturval_spacemouse");

    // 3. Plasticity
    let plasticity_dir = detect_plasticity_app_dir();
    let plasticity_dll = plasticity_dir.as_ref().map(|d| d.join("siappdll.dll"));
    let plasticity_installed = plasticity_dll
        .as_ref()
        .is_some_and(|p| p.is_file() && p.metadata().map(|m| m.len() < 500_000).unwrap_or(false));
    let siapp_artifact = find_dll_artifact("siappdll.dll");

    // 4. Nomad Sculpt
    let nomad_dir = detect_nomad_dir();
    let nomad_dll = nomad_dir.as_ref().map(|d| d.join("TDxNavLib.dll"));
    let nomad_installed = nomad_dll
        .as_ref()
        .is_some_and(|p| p.is_file() && p.metadata().map(|m| m.len() < 500_000).unwrap_or(false));
    let navlib_artifact = find_dll_artifact("TDxNavLib.dll");

    vec![
        IntegrationStatus {
            id: "blender".to_string(),
            name: "Blender".to_string(),
            detected: blender_target.is_some(),
            installed: blender_installed,
            target_path: blender_target.map(|p| p.to_string_lossy().to_string()),
            artifact_ready: blender_artifact.is_some(),
            details: if blender_installed {
                "Плагин установлен в Blender".to_string()
            } else {
                "Требуется установить плагин".to_string()
            },
            projects: blender_dirs
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
        },
        IntegrationStatus {
            id: "godot".to_string(),
            name: "Godot Engine".to_string(),
            detected: !godot_projects.is_empty(),
            installed: godot_installed,
            target_path: godot_projects.first().cloned(),
            artifact_ready: godot_artifact.is_some(),
            details: if godot_projects.is_empty() {
                "Проекты Godot не найдены".to_string()
            } else {
                format!("Найдено проектов: {}", godot_projects.len())
            },
            projects: godot_projects,
        },
        IntegrationStatus {
            id: "plasticity".to_string(),
            name: "Plasticity".to_string(),
            detected: plasticity_dir.is_some(),
            installed: plasticity_installed,
            target_path: plasticity_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
            artifact_ready: siapp_artifact.is_some(),
            details: if plasticity_installed {
                "Мост WturVal установлен в папку приложения".to_string()
            } else if plasticity_dir.is_some() {
                "Готово к установке (могут потребоваться права администратора)".to_string()
            } else {
                "Папка C:\\Program Files\\Plasticity\\app-* не найдена".to_string()
            },
            projects: Vec::new(),
        },
        IntegrationStatus {
            id: "nomad".to_string(),
            name: "Nomad Sculpt".to_string(),
            detected: nomad_dir.is_some(),
            installed: nomad_installed,
            target_path: nomad_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
            artifact_ready: navlib_artifact.is_some(),
            details: if nomad_installed {
                "Мост WturVal установлен в папку приложения".to_string()
            } else if nomad_dir.is_some() {
                "Готово к установке (могут потребоваться права администратора)".to_string()
            } else {
                "Папка C:\\Program Files\\Nomad Sculpt не найдена".to_string()
            },
            projects: Vec::new(),
        },
    ]
}

#[tauri::command]
async fn install_integration(target: String, target_path: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || install_integration_sync(target, target_path))
        .await
        .map_err(|e| format!("{e}"))?
}

fn install_integration_sync(target: String, target_path: Option<String>) -> Result<String, String> {
    match target.as_str() {
        "blender" => {
            let addons_dir = target_path
                .map(PathBuf::from)
                .or_else(|| detect_blender_addons_dirs().into_iter().next())
                .ok_or_else(|| "Не найдена папка скриптов Blender".to_string())?;
            fs::create_dir_all(&addons_dir).map_err(|e| format!("Не удалось создать папку: {e}"))?;
            if let Some(src_dir) = find_plugin_dir("blender/wturval_spacemouse") {
                let dst = addons_dir.join("wturval_spacemouse");
                copy_dir_recursive(&src_dir, &dst).map_err(|e| format!("{e:#}"))?;
                Ok(format!("Аддон Blender скопирован в {}", dst.display()))
            } else if let Some(zip_path) = find_plugin_dir("blender/wturval_spacemouse.zip") {
                let dst_zip = addons_dir.join("wturval_spacemouse.zip");
                fs::copy(&zip_path, &dst_zip).map_err(|e| format!("{e}"))?;
                Ok(format!(
                    "Архив скопирован в {}. Установите его в Blender: Preferences → Extensions → Install from Disk",
                    dst_zip.display()
                ))
            } else {
                Err("Не найден артефакт плагина Blender (plugins/blender/wturval_spacemouse)".to_string())
            }
        }
        "godot" => {
            let project_dir = target_path
                .map(PathBuf::from)
                .ok_or_else(|| "Выберите проект Godot".to_string())?;
            let src = find_plugin_dir("godot/addons/wturval_spacemouse")
                .ok_or_else(|| "Не найден плагин plugins/godot/addons/wturval_spacemouse".to_string())?;
            let dst = project_dir.join("addons").join("wturval_spacemouse");
            copy_dir_recursive(&src, &dst).map_err(|e| format!("{e:#}"))?;

            let project_file = project_dir.join("project.godot");
            if project_file.is_file() {
                let content = fs::read_to_string(&project_file).map_err(|e| format!("{e}"))?;
                let patched =
                    patch_godot_project_enabled(&content, "res://addons/wturval_spacemouse/plugin.cfg");
                fs::write(&project_file, patched).map_err(|e| format!("{e}"))?;
            }
            Ok(format!("Плагин Godot установлен и включён в {}", project_dir.display()))
        }
        "plasticity" => {
            let dir = target_path
                .map(PathBuf::from)
                .or_else(detect_plasticity_app_dir)
                .ok_or_else(|| "Не найдена папка установки Plasticity".to_string())?;
            let src = find_dll_artifact("siappdll.dll")
                .ok_or_else(|| "Не найден собранный siappdll.dll (выполните cargo build --release -p wturval-siapp)".to_string())?;
            let dst = dir.join("siappdll.dll");
            fs::copy(&src, &dst).map_err(|e| {
                format!(
                    "Ошибка копирования в {} ({e}). Закройте Plasticity и при необходимости запустите конфигуратор от имени администратора.",
                    dst.display()
                )
            })?;
            Ok(format!("siappdll.dll установлен в {}", dst.display()))
        }
        "nomad" => {
            let dir = target_path
                .map(PathBuf::from)
                .or_else(detect_nomad_dir)
                .ok_or_else(|| "Не найдена папка установки Nomad Sculpt".to_string())?;
            let src = find_dll_artifact("TDxNavLib.dll")
                .ok_or_else(|| "Не найден собранный TDxNavLib.dll (выполните cargo build --release -p wturval-navlib)".to_string())?;
            let dst = dir.join("TDxNavLib.dll");
            fs::copy(&src, &dst).map_err(|e| {
                format!(
                    "Ошибка копирования в {} ({e}). Закройте Nomad Sculpt и при необходимости запустите конфигуратор от имени администратора.",
                    dst.display()
                )
            })?;
            Ok(format!("TDxNavLib.dll установлен в {}", dst.display()))
        }
        other => Err(format!("Неизвестная интеграция: {other}")),
    }
}

#[tauri::command]
async fn check_ffmpeg_installed() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(windows)]
        if let Ok(curr) = std::env::current_exe() {
            if let Some(dir) = curr.parent() {
                if dir.join("ffmpeg.exe").is_file() {
                    return true;
                }
            }
        }
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.arg("-version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.status().is_ok_and(|s| s.success())
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
async fn install_ffmpeg_winget() -> Result<String, String> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "WturVal — FFmpeg",
                "cmd",
                "/K",
                "winget install --id Gyan.FFmpeg -e --accept-source-agreements --accept-package-agreements",
            ])
            .spawn()
            .map_err(|e| format!("Не удалось запустить winget: {e}"))?;
        Ok("started".to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Установите ffmpeg через пакетный менеджер вашей ОС (brew/apt).".to_string())
    }
}

pub fn run() {
    tauri::Builder::default()
        .setup(|_app| {
            std::thread::spawn(|| {
                let _ = spawn_daemon_if_not_running();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_config,
            save_config,
            get_daemon_status,
            daemon_control,
            start_daemon,
            stop_daemon,
            pick_screensaver_files,
            pick_screensaver_folder,
            pick_cell_icon,
            read_icon_data_url,
            render_lcd_preview,
            list_button_catalog,
            inspect_integrations,
            install_integration,
            check_ffmpeg_installed,
            install_ffmpeg_winget,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WturVal GUI");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_button_catalog_has_all_31_unique_buttons() {
        let catalog = build_button_catalog();
        assert_eq!(catalog.len(), 31);
        let ids: std::collections::HashSet<&str> = catalog.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids.len(), 31);
        assert_eq!(catalog.iter().filter(|b| b.function_index.is_some()).count(), 12);
    }

    #[test]
    fn test_parse_godot_projects_cfg() {
        let sample = "[general]\n\n[G:/Projects/Demo]\nfavorite=false\n\n[C://Work/Game]\nfavorite=true\n";
        let projects = parse_godot_projects_cfg(sample);
        assert_eq!(projects, vec!["G:/Projects/Demo", "C:/Work/Game"]);
    }

    #[test]
    fn test_patch_godot_project_enabled_idempotent() {
        let base = "config_version=5\n[application]\nconfig/name=\"Demo\"\n";
        let plugin = "res://addons/wturval_spacemouse/plugin.cfg";
        let once = patch_godot_project_enabled(base, plugin);
        assert!(once.contains("[editor_plugins]"));
        assert!(once.contains(&format!("enabled=PackedStringArray(\"{plugin}\")")));
        let twice = patch_godot_project_enabled(&once, plugin);
        assert_eq!(once, twice);

        let existing = "[editor_plugins]\nenabled=PackedStringArray(\"res://addons/other/plugin.cfg\")\n";
        let merged = patch_godot_project_enabled(existing, plugin);
        assert!(merged.contains("\"res://addons/other/plugin.cfg\", \"res://addons/wturval_spacemouse/plugin.cfg\""));
    }
}
