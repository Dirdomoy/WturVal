use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use wturval_core::lcd_render::WidgetLine;

#[derive(Debug, Clone, Serialize, Default)]
pub struct DaemonStatusSnapshot {
    pub hid_connected: bool,
    pub lcd_connected: bool,
    pub active_process: Option<String>,
    pub profile_name: String,
    pub layer_name: String,
    pub layer_index: usize,
    pub lock_rotation: bool,
    pub lock_translation: bool,
    pub dominant_axis: bool,
    pub led_on: bool,
    pub soft_brightness: f32,
    pub idle_phase: String,
    pub last_axes: [f32; 6],
    pub pressed_buttons: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum IpcCommand {
    ShowTextWidget {
        title: String,
        lines: Vec<WidgetLine>,
    },
    ClearWidget,
    ReloadConfig,
    ToggleLed,
    NextLayer,
    SetSoftBrightness(f32),
    Shutdown,
}

#[derive(Debug, Deserialize)]
struct TextWidgetReq {
    title: String,
    lines: Vec<WidgetLine>,
}

#[derive(Debug, Deserialize)]
struct ControlReq {
    action: String,
    value: Option<f32>,
}

pub fn spawn_ipc_server(
    port: u16,
    snapshot: Arc<Mutex<DaemonStatusSnapshot>>,
    tx: Sender<IpcCommand>,
    shutdown: Arc<AtomicBool>,
) -> anyhow::Result<thread::JoinHandle<()>> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;

    let handle = thread::spawn(move || {
        while !shutdown.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_client(stream, &snapshot, &tx);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
    Ok(handle)
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_nonblocking(false);

    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    }

    let headers_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = headers_str.lines();
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let content_len = lines
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.eq_ignore_ascii_case("Content-Length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
        .min(256 * 1024);

    while buf.len() < header_end + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let body = buf[header_end..(header_end + content_len).min(buf.len())].to_vec();
    Some((method, path, body))
}

fn write_json_response(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn handle_client(
    mut stream: TcpStream,
    snapshot: &Arc<Mutex<DaemonStatusSnapshot>>,
    tx: &Sender<IpcCommand>,
) {
    let _ = stream.set_nodelay(true);
    let Some((method, path, body)) = read_http_request(&mut stream) else {
        return;
    };

    match (method.as_str(), path.as_str()) {
        ("GET", "/status") => {
            let json = match snapshot.lock() {
                Ok(guard) => serde_json::to_string(&*guard).unwrap_or_else(|_| "{}".into()),
                Err(_) => "{}".into(),
            };
            write_json_response(&mut stream, "200 OK", &json);
        }
        ("POST", "/widget/text") => match serde_json::from_slice::<TextWidgetReq>(&body) {
            Ok(req) => {
                let _ = tx.send(IpcCommand::ShowTextWidget {
                    title: req.title,
                    lines: req.lines,
                });
                write_json_response(&mut stream, "200 OK", r#"{"ok":true}"#);
            }
            Err(e) => {
                write_json_response(
                    &mut stream,
                    "400 Bad Request",
                    &format!(r#"{{"ok":false,"error":"{e}"}}"#),
                );
            }
        },
        ("POST", "/widget/clear") => {
            let _ = tx.send(IpcCommand::ClearWidget);
            write_json_response(&mut stream, "200 OK", r#"{"ok":true}"#);
        }
        ("POST", "/config/reload") => {
            let _ = tx.send(IpcCommand::ReloadConfig);
            write_json_response(&mut stream, "200 OK", r#"{"ok":true}"#);
        }
        ("POST", "/control") => match serde_json::from_slice::<ControlReq>(&body) {
            Ok(req) => {
                let cmd = match req.action.as_str() {
                    "toggle_led" => Some(IpcCommand::ToggleLed),
                    "next_layer" => Some(IpcCommand::NextLayer),
                    "set_soft_brightness" => Some(IpcCommand::SetSoftBrightness(req.value.unwrap_or(0.5))),
                    "shutdown" => Some(IpcCommand::Shutdown),
                    _ => None,
                };
                if let Some(c) = cmd {
                    let _ = tx.send(c);
                    write_json_response(&mut stream, "200 OK", r#"{"ok":true}"#);
                } else {
                    write_json_response(
                        &mut stream,
                        "400 Bad Request",
                        r#"{"ok":false,"error":"unknown action"}"#,
                    );
                }
            }
            Err(e) => {
                write_json_response(
                    &mut stream,
                    "400 Bad Request",
                    &format!(r#"{{"ok":false,"error":"{e}"}}"#),
                );
            }
        },
        _ => {
            write_json_response(&mut stream, "404 Not Found", r#"{"ok":false,"error":"not found"}"#);
        }
    }
}
