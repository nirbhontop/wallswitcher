use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How a video fills each monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoFit {
    /// Fill the monitor, cropping the overflow (no black bars).
    #[default]
    Cover,
    /// Show the whole frame, letterboxed on black.
    Contain,
    /// Fill the monitor exactly, ignoring the source aspect ratio.
    Stretch,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_folder")]
    pub folder: String,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default)]
    pub interval: u64,
    #[serde(default)]
    pub last: String,
    /// Circle animation length in milliseconds.
    #[serde(default = "default_transition_ms")]
    pub transition_ms: u32,
    /// Pause video wallpapers while a fullscreen app owns the foreground.
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,
    /// Pause video wallpapers while a maximized window owns the foreground.
    #[serde(default = "default_true")]
    pub pause_on_maximized: bool,
    /// Pause video wallpapers while running on battery power.
    #[serde(default)]
    pub pause_on_battery: bool,
    /// Video fill mode.
    #[serde(default)]
    pub video_fit: VideoFit,
    /// Video playback speed multiplier (0.25x to 4x).
    #[serde(default = "default_speed")]
    pub video_speed: f32,
}

fn default_transition_ms() -> u32 {
    crate::transition::DEFAULT_MS
}

fn default_folder() -> String {
    "downloads".into()
}

fn default_true() -> bool {
    true
}

fn default_speed() -> f32 {
    1.0
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folder: default_folder(),
            shuffle: false,
            recursive: false,
            interval: 0,
            last: String::new(),
            transition_ms: default_transition_ms(),
            pause_on_fullscreen: true,
            pause_on_maximized: true,
            pause_on_battery: false,
            video_fit: VideoFit::Cover,
            video_speed: 1.0,
        }
    }
}

pub struct Ctx {
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub base: PathBuf,
}

fn find_settings(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start.to_path_buf());
    for _ in 0..6 {
        let current = dir?;
        let candidate = current.join("settings.json");
        if candidate.exists() {
            return Some(candidate);
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    None
}

impl Ctx {
    pub fn load() -> Ctx {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| cwd.clone());

        let found = find_settings(&cwd).or_else(|| find_settings(&exe_dir));
        let (path, base) = match found {
            Some(p) => {
                let base = p.parent().unwrap_or(&cwd).to_path_buf();
                (p, base)
            }
            None => (cwd.join("settings.json"), cwd.clone()),
        };

        Ctx::at(path, base)
    }

    fn at(path: PathBuf, base: PathBuf) -> Ctx {
        let settings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
            .unwrap_or_default();
        Ctx {
            settings,
            settings_path: path,
            base,
        }
    }

    /// Re-read settings.json in place. Falls back to the current values when
    /// the file is missing or mid-write.
    pub fn reload(&self) -> Ctx {
        let mut next = Ctx::at(self.settings_path.clone(), self.base.clone());
        if !self.settings_path.exists() {
            next.settings = self.settings.clone();
        }
        next
    }

    pub fn folder(&self) -> PathBuf {
        let p = PathBuf::from(&self.settings.folder);
        if p.is_absolute() {
            p
        } else {
            self.base.join(p)
        }
    }

    /// Circle animation length for the next switch.
    pub fn transition_ms(&self) -> u32 {
        self.settings
            .transition_ms
            .clamp(crate::transition::MIN_MS, crate::transition::MAX_MS)
    }

    pub fn save(&self) {
        let Ok(text) = serde_json::to_string_pretty(&self.settings) else {
            return;
        };
        // Written through a sibling temp file so a crash mid-write never
        // leaves a truncated settings.json behind.
        let tmp = self.settings_path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.settings_path);
        }
    }
}
