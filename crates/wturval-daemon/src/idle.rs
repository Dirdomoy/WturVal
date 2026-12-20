use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use wturval_core::config::{LcdConfig, ScreensaverConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdlePhase {
    Active,
    Screensaver { slide_index: usize },
    Sleeping,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleTransition {
    None,
    ShowScreensaver(PathBuf),
    EnterSleep { turn_off_led: bool },
    WakeUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Gif,
    Video,
}

pub fn media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" => Some(MediaKind::Image),
        "gif" => Some(MediaKind::Gif),
        "mp4" | "webm" | "mkv" | "mov" | "avi" => Some(MediaKind::Video),
        _ => None,
    }
}

fn collect_slides(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in paths {
        let p = Path::new(raw);
        if p.is_file() && media_kind(p).is_some() {
            out.push(p.to_path_buf());
        } else if p.is_dir() {
            if let Ok(entries) = fs::read_dir(p) {
                let mut dir_imgs: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|de| de.path()))
                    .filter(|path| path.is_file() && media_kind(path).is_some())
                    .collect();
                dir_imgs.sort();
                out.extend(dir_imgs);
            }
        }
    }
    out
}

pub struct IdleManager {
    last_activity: Instant,
    last_slide_at: Option<Instant>,
    phase: IdlePhase,
    slides: Vec<PathBuf>,
}

impl IdleManager {
    pub fn new(now: Instant, ss: &ScreensaverConfig) -> Self {
        Self {
            last_activity: now,
            last_slide_at: None,
            phase: IdlePhase::Active,
            slides: collect_slides(&ss.paths),
        }
    }

    pub fn reload_slides(&mut self, ss: &ScreensaverConfig) {
        self.slides = collect_slides(&ss.paths);
    }

    pub fn contains_slide(&self, path: &Path) -> bool {
        self.slides.iter().any(|p| p == path)
    }

    pub fn clear_screensaver(&mut self) {
        if matches!(self.phase, IdlePhase::Screensaver { .. }) {
            self.phase = IdlePhase::Active;
            self.last_slide_at = None;
        }
    }

    pub fn phase(&self) -> IdlePhase {
        self.phase
    }

    pub fn on_activity(&mut self, now: Instant) -> IdleTransition {
        self.last_activity = now;
        if self.phase != IdlePhase::Active {
            self.phase = IdlePhase::Active;
            self.last_slide_at = None;
            IdleTransition::WakeUp
        } else {
            IdleTransition::None
        }
    }

    pub fn tick(&mut self, now: Instant, lcd: &LcdConfig, ss: &ScreensaverConfig) -> IdleTransition {
        let idle = now.saturating_duration_since(self.last_activity);

        if lcd.idle_sleep_secs > 0 && idle >= Duration::from_secs(lcd.idle_sleep_secs) {
            if self.phase != IdlePhase::Sleeping {
                self.phase = IdlePhase::Sleeping;
                return IdleTransition::EnterSleep {
                    turn_off_led: lcd.idle_turn_off_led,
                };
            }
            return IdleTransition::None;
        }

        if ss.enabled
            && !self.slides.is_empty()
            && idle >= Duration::from_secs(ss.start_after_secs)
            && self.phase != IdlePhase::Sleeping
        {
            let interval = Duration::from_secs(ss.interval_secs.max(1));
            match self.phase {
                IdlePhase::Active => {
                    self.phase = IdlePhase::Screensaver { slide_index: 0 };
                    self.last_slide_at = Some(now);
                    return IdleTransition::ShowScreensaver(self.slides[0].clone());
                }
                IdlePhase::Screensaver { slide_index } => {
                    let due = self
                        .last_slide_at
                        .map(|t| now.saturating_duration_since(t) >= interval)
                        .unwrap_or(true);
                    if due && self.slides.len() > 1 {
                        let next = (slide_index + 1) % self.slides.len();
                        self.phase = IdlePhase::Screensaver { slide_index: next };
                        self.last_slide_at = Some(now);
                        return IdleTransition::ShowScreensaver(self.slides[next].clone());
                    }
                }
                IdlePhase::Sleeping => {}
            }
        }

        IdleTransition::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_idle_active_screensaver_sleep_wake_cycle() {
        let t0 = Instant::now();
        let lcd = LcdConfig {
            idle_sleep_secs: 600,
            idle_turn_off_led: true,
            ..Default::default()
        };
        let ss = ScreensaverConfig {
            enabled: true,
            start_after_secs: 180,
            interval_secs: 15,
            max_fps: 12,
            paths: vec![],
        };

        let mut mgr = IdleManager::new(t0, &ss);
        mgr.slides = vec![PathBuf::from("a.jpg"), PathBuf::from("b.png")];

        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(60), &lcd, &ss),
            IdleTransition::None
        );
        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(180), &lcd, &ss),
            IdleTransition::ShowScreensaver(PathBuf::from("a.jpg"))
        );
        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(195), &lcd, &ss),
            IdleTransition::ShowScreensaver(PathBuf::from("b.png"))
        );
        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(600), &lcd, &ss),
            IdleTransition::EnterSleep { turn_off_led: true }
        );
        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(615), &lcd, &ss),
            IdleTransition::None
        );
        assert_eq!(
            mgr.on_activity(t0 + Duration::from_secs(620)),
            IdleTransition::WakeUp
        );
        assert_eq!(mgr.phase(), IdlePhase::Active);
    }

    #[test]
    fn test_reload_slides_clears_removed_active_screensaver() {
        let t0 = Instant::now();
        let lcd = LcdConfig::default();
        let ss = ScreensaverConfig {
            enabled: true,
            start_after_secs: 5,
            interval_secs: 15,
            max_fps: 12,
            paths: vec![],
        };
        let mut mgr = IdleManager::new(t0, &ss);
        mgr.slides = vec![PathBuf::from("keep.png")];
        assert!(mgr.contains_slide(Path::new("keep.png")));
        assert!(!mgr.contains_slide(Path::new("removed.gif")));
        assert_eq!(
            mgr.tick(t0 + Duration::from_secs(5), &lcd, &ss),
            IdleTransition::ShowScreensaver(PathBuf::from("keep.png"))
        );
        mgr.clear_screensaver();
        assert_eq!(mgr.phase(), IdlePhase::Active);
    }
}
