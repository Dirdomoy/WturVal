use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use wturval_core::lcd::{rgb24_to_bgr565, GifFrameStream, LCD_HEIGHT, LCD_WIDTH};

use crate::idle::{media_kind, MediaKind};

const RGB24_FRAME_BYTES: usize = LCD_WIDTH * LCD_HEIGHT * 3;

enum Backend {
    Gif {
        stream: GifFrameStream,
        next_due: Instant,
        min_frame_dur: Duration,
    },
    Video {
        child: Child,
        stop: Arc<AtomicBool>,
        latest_frame: Arc<Mutex<Option<Vec<u8>>>>,
        next_due: Instant,
        frame_dur: Duration,
    },
}

/// Streams animated GIFs (pure Rust) and looping videos (via `ffmpeg` stdout pipe)
/// downscaled to 640x150 at <=15 FPS with constant low memory usage.
pub struct MediaPlayer {
    backend: Backend,
}

impl MediaPlayer {
    pub fn open(path: &Path, max_fps: u8) -> Option<Self> {
        let fps = max_fps.clamp(1, 15);
        let min_frame_dur = Duration::from_millis((1000 / u64::from(fps)).max(1));

        match media_kind(path)? {
            MediaKind::Gif => {
                let stream = GifFrameStream::open(path).ok()?;
                Some(Self {
                    backend: Backend::Gif {
                        stream,
                        next_due: Instant::now(),
                        min_frame_dur,
                    },
                })
            }
            MediaKind::Video => spawn_video_player(path, fps, min_frame_dur),
            MediaKind::Image => None,
        }
    }

    pub fn poll_frame(&mut self, now: Instant, soft_brightness: f32) -> Option<Vec<u16>> {
        match &mut self.backend {
            Backend::Gif {
                stream,
                next_due,
                min_frame_dur,
            } => {
                if now < *next_due {
                    return None;
                }
                let (bmp, gif_delay) = stream.next_frame(soft_brightness).ok()?;
                *next_due = now + gif_delay.max(*min_frame_dur);
                Some(bmp)
            }
            Backend::Video {
                latest_frame,
                next_due,
                frame_dur,
                ..
            } => {
                if now < *next_due {
                    return None;
                }
                let rgb = latest_frame.lock().ok()?.take()?;
                *next_due = now + *frame_dur;
                Some(rgb24_to_bgr565(&rgb, soft_brightness))
            }
        }
    }
}

impl Drop for MediaPlayer {
    fn drop(&mut self) {
        if let Backend::Video { child, stop, .. } = &mut self.backend {
            stop.store(true, Ordering::Relaxed);
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn find_ffmpeg_binary() -> std::path::PathBuf {
    #[cfg(windows)]
    if let Ok(curr) = std::env::current_exe() {
        if let Some(dir) = curr.parent() {
            let sibling = dir.join("ffmpeg.exe");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    std::path::PathBuf::from("ffmpeg")
}

fn spawn_video_player(path: &Path, fps: u8, frame_dur: Duration) -> Option<MediaPlayer> {
    let mut cmd = Command::new(find_ffmpeg_binary());
    cmd.args(["-v", "error", "-stream_loop", "-1", "-i"])
        .arg(path)
        .args([
            "-vf",
            &format!("scale={LCD_WIDTH}:{LCD_HEIGHT}:flags=bilinear,fps={fps}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let stop = Arc::new(AtomicBool::new(false));
    let latest_frame = Arc::new(Mutex::new(None));
    let stop_reader = Arc::clone(&stop);
    let frame_slot = Arc::clone(&latest_frame);

    thread::spawn(move || {
        let mut buf = vec![0u8; RGB24_FRAME_BYTES];
        while !stop_reader.load(Ordering::Relaxed) {
            if stdout.read_exact(&mut buf).is_err() {
                break;
            }
            if let Ok(mut guard) = frame_slot.lock() {
                *guard = Some(buf.clone());
            }
            // Pace reader slightly so ffmpeg doesn't spin far ahead when LCD drops frames
            thread::sleep(frame_dur / 2);
        }
    });

    Some(MediaPlayer {
        backend: Backend::Video {
            child,
            stop,
            latest_frame,
            next_due: Instant::now(),
            frame_dur,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wturval_core::lcd::{rgb_to_bgr565, LCD_PIXEL_COUNT};

    #[test]
    fn test_media_kind_extensions() {
        assert_eq!(media_kind(Path::new("a.png")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("b.JPG")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("c.jpeg")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("d.gif")), Some(MediaKind::Gif));
        assert_eq!(media_kind(Path::new("e.mp4")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("f.WebM")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("g.mkv")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("h.mov")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("i.avi")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("j.txt")), None);
    }

    #[test]
    fn test_rgb24_to_bgr565_length_and_padding() {
        let short_rgb = [255u8, 0, 0, 0, 255, 0];
        let bmp = rgb24_to_bgr565(&short_rgb, 1.0);
        assert_eq!(bmp.len(), LCD_PIXEL_COUNT);
        assert_eq!(bmp[0], rgb_to_bgr565(255, 0, 0));
        assert_eq!(bmp[1], rgb_to_bgr565(0, 255, 0));
        assert_eq!(bmp[2], 0);
    }
}
