//! Persisted settings and defaults used across the reader UI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
/// Persisted reader settings.
pub struct AppConfig {
    /// Store downloaded web-archive images as temporary files instead of memory.
    pub web_cache_to_temp_files: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            web_cache_to_temp_files: true,
        }
    }
}

impl AppConfig {
    /// Load settings from the platform configuration directory.
    ///
    /// A missing file uses defaults; invalid contents or other I/O failures
    /// are returned as an error.
    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;
        match std::fs::read_to_string(&path) {
            Ok(contents) => toml::from_str(&contents)
                .map_err(|error| format!("Failed to parse {}: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Failed to read {}: {error}", path.display())),
        }
    }

    /// Create the configuration directory and write the current settings.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path()?;
        let parent = path
            .parent()
            .ok_or_else(|| "Configuration path has no parent directory".to_string())?;
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
        let contents = toml::to_string_pretty(self)
            .map_err(|error| format!("Failed to serialize configuration: {error}"))?;
        std::fs::write(&path, contents)
            .map_err(|error| format!("Failed to write {}: {error}", path.display()))
    }

    fn path() -> Result<std::path::PathBuf, String> {
        directories::ProjectDirs::from("com", "comic-suite", "Comic Suite")
            .map(|dirs| dirs.config_dir().join("config.toml"))
            .ok_or_else(|| "Unable to determine application configuration directory".to_string())
    }
}

pub const NAME: &str = concat!("Comic Reader ", env!("CARGO_PKG_VERSION"));
/// Default window width.
pub const WIN_WIDTH: f32 = 720.0;
/// Default window height.
pub const WIN_HEIGHT: f32 = 1080.0;
/// Number of images to keep in cache.
pub const CACHE_SIZE: usize = 20;
/// Border size for image display.
// pub const BORDER_SIZE: f32 = 100.0;
/// Margin between pages in dual mode.
pub const PAGE_MARGIN_SIZE: usize = 0;
/// Default dual page mode.
pub const DEFAULT_DUAL_PAGE_MODE: bool = false;
/// Default reading direction.
pub const DEFAULT_RIGHT_TO_LEFT: bool = false;
/// Whether reading direction affects arrow keys.
// pub const READING_DIRECTION_AFFECTS_ARROWS: bool = true;
/// How many pages ahead to pre-cache.
pub const READ_AHEAD: usize = 16;
/// Pages to pre-cache for remote archives.
pub const READ_AHEAD_WEB: usize = 4;
/// Default duration, in seconds, for transient UI log messages.
pub const LOG_TIMEOUT: usize = 2;
