//! Persisted settings and defaults used across the reader UI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
/// Appearance preference for the application window.
pub enum Appearance {
    /// Follow the operating system's light/dark setting.
    #[default]
    System,
    /// Use a light color scheme.
    Light,
    /// Use a dark color scheme.
    Dark,
}

impl Appearance {
    pub fn theme_preference(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
/// Persisted reader settings.
pub struct AppConfig {
    /// Store downloaded web-archive images as temporary files instead of memory.
    pub web_cache_to_temp_files: bool,
    /// Application appearance; system follows the operating system.
    pub appearance: Appearance,
    /// UI scale factor applied to the entire interface.
    pub ui_scale: f32,
    /// Open comics in dual-page mode by default.
    pub double_page_mode: bool,
    /// Open comics in right-to-left reading order by default.
    pub right_to_left: bool,
    /// Default slideshow delay in seconds.
    pub slideshow_interval_secs: f32,
    /// Last directory shown by the folder browser.
    pub last_folder_directory: Option<String>,
    /// Most recently opened archive and folder paths, newest first.
    pub recent_comics: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            web_cache_to_temp_files: true,
            appearance: Appearance::System,
            ui_scale: 1.0,
            double_page_mode: DEFAULT_DUAL_PAGE_MODE,
            right_to_left: DEFAULT_RIGHT_TO_LEFT,
            slideshow_interval_secs: 5.0,
            last_folder_directory: None,
            recent_comics: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Put a path at the front of the recent list and retain at most 12 entries.
    pub fn record_recent_comic(&mut self, path: &std::path::Path) {
        let path = path.to_string_lossy().into_owned();
        self.recent_comics.retain(|recent| recent != &path);
        self.recent_comics.insert(0, path);
        self.recent_comics.truncate(12);
    }

    /// Load settings from the platform configuration directory.
    ///
    /// A missing file uses defaults; invalid contents or other I/O failures
    /// are returned as an error.
    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;
        match std::fs::read_to_string(&path) {
            Ok(contents) => {
                let mut config: Self = toml::from_str(&contents)
                    .map_err(|error| format!("Failed to parse {}: {error}", path.display()))?;
                config.ui_scale = if config.ui_scale.is_finite() {
                    config.ui_scale.clamp(0.75, 1.5)
                } else {
                    Self::default().ui_scale
                };
                config.slideshow_interval_secs = if config.slideshow_interval_secs.is_finite() {
                    config.slideshow_interval_secs.clamp(1.0, 60.0)
                } else {
                    Self::default().slideshow_interval_secs
                };
                Ok(config)
            }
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

#[cfg(test)]
mod tests {
    use super::{AppConfig, Appearance};

    #[test]
    fn older_settings_load_with_defaults_for_new_options() {
        let config: AppConfig =
            toml::from_str("web_cache_to_temp_files = false").expect("valid legacy settings");

        assert!(!config.web_cache_to_temp_files);
        assert_eq!(config.appearance, Appearance::System);
        assert_eq!(config.ui_scale, 1.0);
        assert!(!config.double_page_mode);
        assert!(!config.right_to_left);
        assert_eq!(config.slideshow_interval_secs, 5.0);
        assert_eq!(config.last_folder_directory, None);
        assert!(config.recent_comics.is_empty());
    }

    #[test]
    fn appearance_round_trips_as_a_readable_setting() {
        let config = AppConfig {
            appearance: Appearance::Dark,
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).expect("settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("settings deserialize");

        assert_eq!(restored.appearance, Appearance::Dark);
    }

    #[test]
    fn folder_browser_path_round_trips() {
        let config = AppConfig {
            last_folder_directory: Some("C:\\Comics".to_string()),
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).expect("settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("settings deserialize");

        assert_eq!(
            restored.last_folder_directory.as_deref(),
            Some("C:\\Comics")
        );
    }

    #[test]
    fn recent_paths_are_unique_newest_first_and_bounded() {
        let mut config = AppConfig::default();
        for index in 0..14 {
            config.record_recent_comic(std::path::Path::new(&format!("comic-{index}.cbz")));
        }
        config.record_recent_comic(std::path::Path::new("comic-10.cbz"));

        assert_eq!(config.recent_comics.len(), 12);
        assert_eq!(config.recent_comics[0], "comic-10.cbz");
        assert_eq!(
            config
                .recent_comics
                .iter()
                .filter(|path| *path == "comic-10.cbz")
                .count(),
            1
        );
    }
}
