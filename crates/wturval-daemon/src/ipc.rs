use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use wturval_core::config::LcdMode;
use wturval_core::lcd_render::{render_now_playing_png, WidgetLine};

use crate::now_playing::NowPlayingReader;

#[derive(Clone, Copy)]
struct AxesShared {
    seq: u64,
    axes: [f32; 6],
    current_mask: u32,
    press_gen: [u8; 32],
}

impl Default for AxesShared {
    fn default() -> Self {
        Self {
            seq: 0,
            axes: [0.0; 6],
            current_mask: 0,
            press_gen: [0; 32],
        }
    }
}

#[derive(Clone)]
pub struct AxesBroadcaster {
    inner: Arc<(Mutex<AxesShared>, Condvar)>,
}

impl AxesBroadcaster {
    pub fn new() -> Self {
        Self {
            inner: Arc::new((Mutex::new(AxesShared::default()), Condvar::new())),
        }
    }

    pub fn publish(&self, axes: [f32; 6], buttons_mask: u32) {
        let (lock, cv) = &*self.inner;
        if let Ok(mut g) = lock.lock() {
            let newly_pressed = buttons_mask & !g.current_mask;
            if axes == g.axes && buttons_mask == g.current_mask && newly_pressed == 0 {
                return;
            }
            for (bit, gen) in g.press_gen.iter_mut().enumerate() {
                if ((newly_pressed >> bit) & 1) != 0 {
                    *gen = gen.wrapping_add(1);
                }
            }
            g.seq = g.seq.wrapping_add(1);
            g.axes = axes;
            g.current_mask = buttons_mask;
            cv.notify_all();
        }
    }

    pub fn current(&self) -> (u64, [f32; 6], u32, [u8; 32]) {
        self.inner
            .0
            .lock()
            .map(|g| (g.seq, g.axes, g.current_mask, g.press_gen))
            .unwrap_or((0, [0.0; 6], 0, [0; 32]))
    }

    pub fn wait_next(
        &self,
        last_seq: u64,
        seen_gen: &mut [u8; 32],
        timeout: Duration,
    ) -> Option<(u64, [f32; 6], u32, u32)> {
        let (lock, cv) = &*self.inner;
        let mut guard = lock.lock().ok()?;
        if guard.seq == last_seq {
            let (g, _) = cv.wait_timeout(guard, timeout).ok()?;
            guard = g;
        }
        if guard.seq == last_seq {
            return None;
        }
        let mut latched = guard.current_mask;
        for (bit, seen) in seen_gen.iter_mut().enumerate() {
            if guard.press_gen[bit] != *seen {
                latched |= 1u32 << bit;
                *seen = guard.press_gen[bit];
            }
        }
        Some((guard.seq, guard.axes, guard.current_mask, latched))
    }
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, slot) in w[..16].iter_mut().enumerate() {
            let off = i * 4;
            *slot = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn ws_accept_key(client_key: &str) -> String {
    const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    let mut input = String::with_capacity(client_key.trim().len() + WS_GUID.len());
    input.push_str(client_key.trim());
    input.push_str(WS_GUID);
    base64_encode(&sha1_digest(input.as_bytes()))
}

fn encode_ws_axes_frame(axes: [f32; 6], current_mask: u32, latched_mask: u32) -> [u8; 34] {
    let mut frame = [0u8; 34];
    frame[0] = 0x82; // FIN = 1, opcode = binary
    frame[1] = 32;   // unmasked server->client: 6 * f32 LE + current_mask u32 LE + latched_mask u32 LE
    for (i, val) in axes.into_iter().enumerate() {
        let off = 2 + i * 4;
        frame[off..off + 4].copy_from_slice(&val.to_le_bytes());
    }
    frame[26..30].copy_from_slice(&current_mask.to_le_bytes());
    frame[30..34].copy_from_slice(&latched_mask.to_le_bytes());
    frame
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DaemonStatusSnapshot {
    pub hid_connected: bool,
    pub lcd_connected: bool,
    pub active_process: Option<String>,
    pub profile_name: String,
    pub layer_name: String,
    pub layer_index: usize,
    pub global_overlay_layer: Option<usize>,
    pub lcd_mode: LcdMode,
    pub lock_rotation: bool,
    pub lock_translation: bool,
    pub dominant_axis: bool,
    pub led_on: bool,
    pub soft_brightness: f32,
    pub idle_phase: String,
    pub last_axes: [f32; 6],
    pub pressed_buttons: Vec<String>,
    pub hid_gap_avg_ms: f32,
    pub hid_gap_max_ms: f32,
    pub hid_burst_max: u16,
    pub lcd_send_ms: f32,
    pub lcd_packet_bytes: u32,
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
    SetLcdMode(LcdMode),
    CycleLcdMode,
    SetSoftBrightness(f32),
    SetGuiContext {
        profile_idx: usize,
        layer_idx: usize,
    },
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
    mode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PreviewMediaReq {
    soft_brightness: Option<f32>,
}

pub fn spawn_ipc_server(
    port: u16,
    snapshot: Arc<Mutex<DaemonStatusSnapshot>>,
    tx: Sender<IpcCommand>,
    axes_bus: AxesBroadcaster,
    np_reader: NowPlayingReader,
    shutdown: Arc<AtomicBool>,
) -> anyhow::Result<thread::JoinHandle<()>> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;

    let handle = thread::spawn(move || {
        while !shutdown.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_client(stream, &snapshot, &tx, &axes_bus, &np_reader, &shutdown);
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

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>, Option<String>)> {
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

    let mut content_len = 0usize;
    let mut ws_key = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("Content-Length") {
                content_len = v.trim().parse::<usize>().unwrap_or(0).min(256 * 1024);
            } else if k.eq_ignore_ascii_case("Sec-WebSocket-Key") {
                ws_key = Some(v.trim().to_string());
            }
        }
    }

    while buf.len() < header_end + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let body = buf[header_end..(header_end + content_len).min(buf.len())].to_vec();
    Some((method, path, body, ws_key))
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
    axes_bus: &AxesBroadcaster,
    np_reader: &NowPlayingReader,
    shutdown: &Arc<AtomicBool>,
) {
    let _ = stream.set_nodelay(true);
    let Some((method, path, body, ws_key)) = read_http_request(&mut stream) else {
        return;
    };

    match (method.as_str(), path.as_str()) {
        ("GET", "/ws/axes") => {
            let Some(key) = ws_key else {
                write_json_response(
                    &mut stream,
                    "400 Bad Request",
                    r#"{"ok":false,"error":"missing Sec-WebSocket-Key"}"#,
                );
                return;
            };
            let accept = ws_accept_key(&key);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if stream.write_all(resp.as_bytes()).is_err() {
                return;
            }
            let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
            let bus = axes_bus.clone();
            let stop = Arc::clone(shutdown);
            thread::spawn(move || {
                let (mut last_seq, init_axes, init_mask, mut seen_gen) = bus.current();
                if stream
                    .write_all(&encode_ws_axes_frame(init_axes, init_mask, init_mask))
                    .is_err()
                {
                    return;
                }
                while !stop.load(Ordering::Relaxed) {
                    if let Some((seq, axes, current_mask, latched_mask)) =
                        bus.wait_next(last_seq, &mut seen_gen, Duration::from_millis(250))
                    {
                        last_seq = seq;
                        if stream
                            .write_all(&encode_ws_axes_frame(axes, current_mask, latched_mask))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            });
        }
        ("GET", "/status") => {
            let json = match snapshot.lock() {
                Ok(guard) => serde_json::to_string(&*guard).unwrap_or_else(|_| "{}".into()),
                Err(_) => "{}".into(),
            };
            write_json_response(&mut stream, "200 OK", &json);
        }
        ("POST", "/preview/media") => {
            let soft = serde_json::from_slice::<PreviewMediaReq>(&body)
                .ok()
                .and_then(|r| r.soft_brightness)
                .unwrap_or(0.5);
            let view = np_reader.snapshot();
            match render_now_playing_png(&view, soft) {
                Ok(png) => {
                    let b64 = base64_encode(&png);
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &format!(r#"{{"ok":true,"png_b64":"{b64}"}}"#),
                    );
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        "500 Internal Server Error",
                        &format!(r#"{{"ok":false,"error":"{e}"}}"#),
                    );
                }
            }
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
                    "set_lcd_mode" => {
                        let m = match req.mode.as_deref() {
                            Some("media") => LcdMode::Media,
                            _ => LcdMode::Keys,
                        };
                        Some(IpcCommand::SetLcdMode(m))
                    }
                    "cycle_lcd_mode" => Some(IpcCommand::CycleLcdMode),
                    "set_soft_brightness" => Some(IpcCommand::SetSoftBrightness(req.value.unwrap_or(0.5))),
                    "set_gui_context" => req.mode.as_deref().and_then(|s| {
                        let (p, l) = s.split_once(':')?;
                        Some(IpcCommand::SetGuiContext {
                            profile_idx: p.parse().ok()?,
                            layer_idx: l.parse().ok()?,
                        })
                    }),
                    "shutdown" => Some(IpcCommand::Shutdown),
                    _ => None,
                };
                let is_shutdown = req.action == "shutdown";
                if let Some(c) = cmd {
                    let _ = tx.send(c);
                    write_json_response(&mut stream, "200 OK", r#"{"ok":true}"#);
                    if is_shutdown {
                        shutdown.store(true, Ordering::Relaxed);
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ws_accept_key_rfc6455_vector() {
        assert_eq!(
            ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn test_encode_ws_axes_frame() {
        let axes = [0.25f32, -0.5, 0.75, -1.0, 0.0, 0.125];
        let current_mask = 0x4008_0001u32;
        let latched_mask = 0x4208_0001u32;
        let frame = encode_ws_axes_frame(axes, current_mask, latched_mask);
        assert_eq!(frame.len(), 34);
        assert_eq!(frame[0], 0x82);
        assert_eq!(frame[1], 32);
        for (i, expected) in axes.into_iter().enumerate() {
            let off = 2 + i * 4;
            let got = f32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]]);
            assert_eq!(got, expected);
        }
        let got_cur = u32::from_le_bytes([frame[26], frame[27], frame[28], frame[29]]);
        let got_latched = u32::from_le_bytes([frame[30], frame[31], frame[32], frame[33]]);
        assert_eq!(got_cur, current_mask);
        assert_eq!(got_latched, latched_mask);
    }

    #[test]
    fn test_axes_broadcaster_latches_sub_millisecond_tap() {
        let bus = AxesBroadcaster::new();
        let (seq0, _, _, mut seen_gen) = bus.current();
        let top_bit = 1u32 << 25;

        // Press and immediate release before reader wakes up (typical 0x1C burst on view keys).
        bus.publish([0.0; 6], top_bit);
        bus.publish([0.0; 6], 0);

        let (seq1, _, cur1, latched1) = bus
            .wait_next(seq0, &mut seen_gen, Duration::from_millis(20))
            .expect("reader should wake with latched tap");
        assert_eq!(cur1, 0);
        assert_eq!(latched1, top_bit);

        // Subsequent motion with no new press must not re-latch the previous tap.
        bus.publish([0.5, 0.0, 0.0, 0.0, 0.0, 0.0], 0);
        let (_, axes2, cur2, latched2) = bus
            .wait_next(seq1, &mut seen_gen, Duration::from_millis(20))
            .expect("reader should receive motion update");
        assert_eq!(axes2[0], 0.5);
        assert_eq!(cur2, 0);
        assert_eq!(latched2, 0);
    }
}
