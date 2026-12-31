//! Settings and local reading progress, kept as JSON in the user's config folder.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const KEIYOUSHI_INDEX: &str = "https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.pb";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReaderMode {
    #[default]
    Strip,
    Paged,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Progress {
    pub page: usize,
    pub read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalRead {
    pub series: PathBuf,
    pub chapter: PathBuf,
    pub time: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LibrarySort {
    #[default]
    Title,
    Unread,
    Added,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub library_dir: String,
    pub java: String,
    pub engine_jar: String,
    /// Use an already running server instead of starting the engine.
    pub server_url: String,
    pub repo_url: String,
    pub mode: ReaderMode,
    pub slice_ratio: f32,
    pub skip_blank: bool,
    pub strip_width: f32,
    pub progress: HashMap<String, Progress>,
    pub history: Vec<LocalRead>,
    pub sort: LibrarySort,
    pub only_unread: bool,
    pub only_downloaded: bool,
    /// Paged reading from right to left, as in Japanese manga.
    pub right_to_left: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library_dir: home().join("Mangas").to_string_lossy().into_owned(),
            java: bundled_java().unwrap_or_else(|| "java".into()),
            engine_jar: bundled_jar().unwrap_or_default(),
            server_url: String::new(),
            repo_url: KEIYOUSHI_INDEX.into(),
            mode: ReaderMode::Strip,
            slice_ratio: 1.5,
            skip_blank: true,
            strip_width: 760.0,
            progress: HashMap::new(),
            history: Vec::new(),
            sort: LibrarySort::Title,
            only_unread: false,
            only_downloaded: false,
            right_to_left: false,
        }
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| ".".into())
}

/// Files shipped next to the executable in the Windows package.
fn beside_exe(path: &str) -> Option<String> {
    let file = std::env::current_exe().ok()?.parent()?.join(path);
    file.is_file().then(|| file.to_string_lossy().into_owned())
}

fn bundled_jar() -> Option<String> {
    beside_exe("engine/Suwayomi-Server.jar")
}

fn bundled_java() -> Option<String> {
    beside_exe(if cfg!(windows) { "jre/bin/javaw.exe" } else { "jre/bin/java" })
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SUWAYOMI_DESKTOP_DIR") {
        return dir.into();
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        Some(home().join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
    };
    base.unwrap_or_else(|| home().join(".config")).join("suwayomi-desktop")
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self::read();
        // The package may have been moved since the settings were saved.
        if !std::path::Path::new(&settings.engine_jar).is_file() {
            settings.engine_jar = bundled_jar().unwrap_or_default();
        }
        if let Some(java) = bundled_java()
            && (settings.java == "java" || !std::path::Path::new(&settings.java).is_file())
        {
            settings.java = java;
        }
        settings
    }

    fn read() -> Self {
        let path = data_dir().join("settings.json");
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // Keep the unreadable file instead of overwriting it on the next save.
                let _ = std::fs::rename(&path, path.with_extension("json.bak"));
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn remember(&mut self, series: PathBuf, chapter: PathBuf) {
        self.history.retain(|h| h.series != series);
        self.history.insert(0, LocalRead { series, chapter, time: now() });
        self.history.truncate(100);
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, dir.join("settings.json"))
    }
}
