use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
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
    /// circle or none.
    #[serde(default = "default_transition")]
    pub transition: String,
    /// Animation length in milliseconds; 0 switches instantly.
    #[serde(default = "default_transition_ms")]
    pub transition_ms: u32,
}

fn default_transition() -> String {
    crate::transition::DEFAULT_NAME.into()
}

fn default_transition_ms() -> u32 {
    crate::transition::DEFAULT_MS
}

fn default_folder() -> String {
    "downloads".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folder: default_folder(),
            shuffle: false,
            recursive: false,
            interval: 0,
            last: String::new(),
            transition: default_transition(),
            transition_ms: default_transition_ms(),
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

    pub fn folder(&self) -> PathBuf {
        let p = PathBuf::from(&self.settings.folder);
        if p.is_absolute() {
            p
        } else {
            self.base.join(p)
        }
    }

    /// The transition for the next switch (`random` resolves per call).
    pub fn transition(&self) -> (crate::transition::Kind, u32) {
        (
            crate::transition::Kind::parse(&self.settings.transition),
            self.settings.transition_ms.min(crate::transition::MAX_MS),
        )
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
