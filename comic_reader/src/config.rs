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
    /// Use a pure-black color scheme for OLED displays.
    Oled,
    /// Use the saved custom color scheme.
    Custom,
}

pub(crate) const MIN_ZOOM_SENSITIVITY: f32 = 0.25;
pub(crate) const MAX_ZOOM_SENSITIVITY: f32 = 3.0;
pub(crate) const DEFAULT_ZOOM_SENSITIVITY: f32 = 1.0;

impl Appearance {
    pub fn theme_preference(self, custom_theme: &egui::Visuals) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark | Self::Oled => egui::ThemePreference::Dark,
            Self::Custom if !custom_theme.dark_mode => egui::ThemePreference::Light,
            Self::Custom => egui::ThemePreference::Dark,
        }
    }

    pub fn apply(self, ctx: &egui::Context, custom_theme: &egui::Visuals) {
        ctx.set_theme(self.theme_preference(custom_theme));
        match self {
            Self::System => {
                ctx.set_visuals_of(egui::Theme::Light, egui::Visuals::light());
                ctx.set_visuals_of(egui::Theme::Dark, egui::Visuals::dark());
            }
            Self::Light => ctx.set_visuals(egui::Visuals::light()),
            Self::Dark => ctx.set_visuals(egui::Visuals::dark()),
            Self::Custom => ctx.set_visuals(custom_theme.clone()),
            Self::Oled => {
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = egui::Color32::BLACK;
                visuals.window_fill = egui::Color32::BLACK;
                visuals.extreme_bg_color = egui::Color32::BLACK;
                visuals.faint_bg_color = egui::Color32::from_gray(8);
                visuals.widgets.noninteractive.bg_fill = egui::Color32::BLACK;
                visuals.widgets.inactive.bg_fill = egui::Color32::from_gray(8);
                visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_gray(12);
                visuals.widgets.hovered.bg_fill = egui::Color32::from_gray(20);
                visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_gray(24);
                visuals.widgets.active.bg_fill = egui::Color32::from_gray(32);
                visuals.widgets.active.weak_bg_fill = egui::Color32::from_gray(40);
                visuals.window_stroke.color = egui::Color32::from_gray(32);
                ctx.set_visuals(visuals);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
/// Persisted reader settings.
pub struct AppConfig {
    /// Application appearance; system follows the operating system.
    pub appearance: Appearance,
    /// Visual settings used by the custom appearance.
    pub custom_theme: egui::Visuals,
    /// Optional application-wide selection and bookmark highlight color.
    pub highlight_color: Option<egui::Color32>,
    /// UI scale factor applied to the entire interface.
    pub ui_scale: f32,
    /// Installed system font family for text, or automatic CJK-aware selection.
    pub system_font_family: Option<String>,
    /// Show the saved current page number on comic thumbnails.
    pub show_resume_page_on_thumbnails: bool,
    /// Open comics in right-to-left reading order by default.
    pub right_to_left: bool,
    /// Whether horizontal arrow keys follow the comic's reading direction.
    pub arrow_keys_follow_reading_direction: bool,
    /// Multiplier for mouse-wheel zoom in image view.
    pub zoom_sensitivity: f32,
    /// Number of local pages to preload after the current page.
    pub read_ahead: usize,
    /// Number of remote pages to preload after the current page.
    pub read_ahead_web: usize,
    /// Non-destructive adjustments applied to pages in the reading view.
    pub image_adjustments: ImageAdjustments,
    /// Default slideshow delay in seconds.
    pub slideshow_interval_secs: f32,
    /// Last directory shown by the folder browser.
    pub last_folder_directory: Option<String>,
    /// Most recently opened archive and folder paths, newest first.
    pub recent_comics: Vec<String>,
    /// User-bookmarked comic and folder paths.
    pub bookmarks: Vec<String>,
    /// Delete the original RAR/7z file after a successful conversion to CBZ.
    pub delete_source_after_conversion: bool,
    /// Show the recent-comics section on the Home screen.
    pub show_recent_comics: bool,
    /// Unload the current comic when navigating to Home or the folder browser.
    pub unload_comic_on_navigation: bool,
    /// Configurable keyboard shortcuts.
    pub controls: crate::controls::Controls,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            appearance: Appearance::System,
            custom_theme: egui::Visuals::dark(),
            highlight_color: None,
            ui_scale: 1.0,
            system_font_family: None,
            show_resume_page_on_thumbnails: true,
            right_to_left: DEFAULT_RIGHT_TO_LEFT,
            arrow_keys_follow_reading_direction: true,
            zoom_sensitivity: DEFAULT_ZOOM_SENSITIVITY,
            read_ahead: READ_AHEAD,
            read_ahead_web: READ_AHEAD_WEB,
            image_adjustments: ImageAdjustments::default(),
            slideshow_interval_secs: 5.0,
            last_folder_directory: None,
            recent_comics: Vec::new(),
            bookmarks: Vec::new(),
            delete_source_after_conversion: false,
            show_recent_comics: true,
            unload_comic_on_navigation: true,
            controls: crate::controls::Controls::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
/// Reader-wide, non-destructive image adjustments.
pub struct ImageAdjustments {
    pub auto_color: bool,
    pub invert: bool,
    pub brightness: i16,
    pub contrast: i16,
    pub saturation: i16,
    pub gamma: i16,
    pub warmth: i16,
    pub sharpening: i16,
}

impl ImageAdjustments {
    fn normalize(&mut self) {
        self.brightness = self.brightness.clamp(-100, 100);
        self.contrast = self.contrast.clamp(-100, 100);
        self.saturation = self.saturation.clamp(-100, 100);
        self.gamma = self.gamma.clamp(-100, 100);
        self.warmth = self.warmth.clamp(-100, 100);
        self.sharpening = self.sharpening.clamp(0, 100);
    }
}

impl AppConfig {
    pub(crate) fn reset_preferences(&mut self) {
        let defaults = Self::default();
        let recent_comics = std::mem::take(&mut self.recent_comics);
        let bookmarks = std::mem::take(&mut self.bookmarks);
        let last_folder_directory = self.last_folder_directory.take();
        *self = Self {
            recent_comics,
            bookmarks,
            last_folder_directory,
            ..defaults
        };
    }

    /// Apply the selected appearance and its reader selection highlight.
    pub fn apply_appearance(&self, ctx: &egui::Context) {
        self.appearance.apply(ctx, &self.custom_theme);
        if let Some(color) = self.highlight_color {
            for theme in [egui::Theme::Light, egui::Theme::Dark] {
                let mut visuals = ctx.style_of(theme).visuals.clone();
                visuals.selection.stroke.color = color;
                ctx.set_visuals_of(theme, visuals);
            }
        }
        let highlight = self.highlight_color.unwrap_or_else(|| {
            if self.appearance == Appearance::Custom {
                self.custom_theme.selection.stroke.color
            } else {
                egui::Color32::LIGHT_BLUE
            }
        });
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique("reader_selection_highlight"), highlight)
        });
    }

    /// Put a path at the front of the recent list and retain at most 12 entries.
    pub fn record_recent_comic(&mut self, path: &std::path::Path) {
        let path = path.to_string_lossy().into_owned();
        self.recent_comics.retain(|recent| recent != &path);
        self.recent_comics.insert(0, path);
        self.recent_comics.truncate(12);
    }

    pub fn toggle_bookmark(&mut self, path: &std::path::Path) -> bool {
        let path = path.to_string_lossy().into_owned();
        if let Some(index) = self.bookmarks.iter().position(|bookmark| bookmark == &path) {
            self.bookmarks.remove(index);
            false
        } else {
            self.bookmarks.push(path);
            true
        }
    }

    /// Replace old archive paths in recent history and bookmarks.
    pub fn replace_comic_path(&mut self, old: &std::path::Path, new: &std::path::Path) {
        let old = old.to_string_lossy();
        let new = new.to_string_lossy().into_owned();
        let mut recent = Vec::new();
        for path in self.recent_comics.drain(..) {
            let path = if path == old { new.clone() } else { path };
            if !recent.contains(&path) {
                recent.push(path);
            }
        }
        recent.truncate(12);
        self.recent_comics = recent;

        let mut bookmarks = Vec::new();
        for path in self.bookmarks.drain(..) {
            let path = if path == old { new.clone() } else { path };
            if !bookmarks.contains(&path) {
                bookmarks.push(path);
            }
        }
        self.bookmarks = bookmarks;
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
                config.normalize();
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Failed to read {}: {error}", path.display())),
        }
    }

    fn normalize(&mut self) {
        self.image_adjustments.normalize();
        self.ui_scale = if self.ui_scale.is_finite() {
            self.ui_scale.clamp(0.75, 1.5)
        } else {
            Self::default().ui_scale
        };
        self.slideshow_interval_secs = if self.slideshow_interval_secs.is_finite() {
            self.slideshow_interval_secs.clamp(1.0, 60.0)
        } else {
            Self::default().slideshow_interval_secs
        };
        self.zoom_sensitivity = if self.zoom_sensitivity.is_finite() {
            self.zoom_sensitivity
                .clamp(MIN_ZOOM_SENSITIVITY, MAX_ZOOM_SENSITIVITY)
        } else {
            DEFAULT_ZOOM_SENSITIVITY
        };
        self.read_ahead = self.read_ahead.min(16);
        self.read_ahead_web = self.read_ahead_web.min(16);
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

pub(crate) fn selection_highlight_color(ctx: &egui::Context) -> egui::Color32 {
    ctx.data(|data| {
        data.get_temp(egui::Id::unique("reader_selection_highlight"))
            .unwrap_or(egui::Color32::LIGHT_BLUE)
    })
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
    use super::{
        AppConfig, Appearance, DEFAULT_ZOOM_SENSITIVITY, ImageAdjustments, MAX_ZOOM_SENSITIVITY,
        MIN_ZOOM_SENSITIVITY, selection_highlight_color,
    };

    #[test]
    fn older_settings_load_with_defaults_for_new_options() {
        let config: AppConfig =
            toml::from_str("web_cache_to_temp_files = false\ndouble_page_mode = true")
                .expect("valid legacy settings");

        assert_eq!(config.appearance, Appearance::System);
        assert_eq!(config.ui_scale, 1.0);
        assert_eq!(config.system_font_family, None);
        assert!(!config.right_to_left);
        assert!(config.arrow_keys_follow_reading_direction);
        assert_eq!(config.zoom_sensitivity, DEFAULT_ZOOM_SENSITIVITY);
        assert_eq!(config.slideshow_interval_secs, 5.0);
        assert_eq!(config.last_folder_directory, None);
        assert!(config.recent_comics.is_empty());
        assert!(config.bookmarks.is_empty());
        assert!(config.show_recent_comics);
        assert!(config.unload_comic_on_navigation);
        assert_eq!(config.controls, crate::controls::Controls::default());
        assert!(
            !toml::to_string(&config)
                .expect("settings serialize")
                .contains("double_page_mode")
        );
    }

    #[test]
    fn unload_navigation_setting_round_trips() {
        let config = AppConfig {
            unload_comic_on_navigation: false,
            ..Default::default()
        };
        let restored: AppConfig = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert!(!restored.unload_comic_on_navigation);
    }

    #[test]
    fn zoom_sensitivity_round_trips_and_invalid_values_are_normalized() {
        let config = AppConfig {
            zoom_sensitivity: 1.75,
            ..Default::default()
        };
        let serialized = toml::to_string(&config).unwrap();
        let mut restored: AppConfig = toml::from_str(&serialized).unwrap();
        restored.normalize();
        assert_eq!(restored.zoom_sensitivity, 1.75);
        for (value, expected) in [
            (-1.0, MIN_ZOOM_SENSITIVITY),
            (100.0, MAX_ZOOM_SENSITIVITY),
            (f32::NAN, DEFAULT_ZOOM_SENSITIVITY),
            (f32::INFINITY, DEFAULT_ZOOM_SENSITIVITY),
        ] {
            restored.zoom_sensitivity = value;
            restored.normalize();
            assert_eq!(restored.zoom_sensitivity, expected);
        }
    }

    #[test]
    fn preload_preferences_round_trip_and_are_bounded() {
        let config = AppConfig {
            read_ahead: 0,
            read_ahead_web: 7,
            ..Default::default()
        };
        let mut restored: AppConfig = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!((restored.read_ahead, restored.read_ahead_web), (0, 7));
        restored.read_ahead = 100;
        restored.read_ahead_web = 100;
        restored.normalize();
        assert_eq!((restored.read_ahead, restored.read_ahead_web), (16, 16));
        let legacy: AppConfig = toml::from_str("").unwrap();
        assert_eq!(
            (legacy.read_ahead, legacy.read_ahead_web),
            (super::READ_AHEAD, super::READ_AHEAD_WEB)
        );
    }

    #[test]
    fn resetting_preferences_preserves_library_data() {
        let mut config = AppConfig {
            appearance: Appearance::Oled,
            recent_comics: vec!["recent.cbz".into()],
            bookmarks: vec!["bookmark.cbz".into()],
            last_folder_directory: Some("comics".into()),
            ..Default::default()
        };
        config.reset_preferences();
        assert_eq!(config.appearance, Appearance::System);
        assert_eq!(config.recent_comics, ["recent.cbz"]);
        assert_eq!(config.bookmarks, ["bookmark.cbz"]);
        assert_eq!(config.last_folder_directory.as_deref(), Some("comics"));
    }

    #[test]
    fn bookmarks_round_trip_and_toggle_without_duplicates() {
        let mut config = AppConfig::default();
        let path = std::path::Path::new("C:\\Comics\\series.cbz");

        assert!(config.toggle_bookmark(path));
        assert!(!config.toggle_bookmark(path));
        assert!(config.bookmarks.is_empty());
        assert!(config.toggle_bookmark(path));

        let serialized = toml::to_string(&config).expect("settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("settings deserialize");
        assert_eq!(restored.bookmarks, vec!["C:\\Comics\\series.cbz"]);
    }

    #[test]
    fn image_adjustments_round_trip_and_default_off_for_old_settings() {
        let config = AppConfig {
            image_adjustments: ImageAdjustments {
                auto_color: true,
                invert: true,
                brightness: -35,
                contrast: 45,
                saturation: -25,
                gamma: 15,
                warmth: -10,
                sharpening: 75,
            },
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(restored.image_adjustments, config.image_adjustments);
        let old: AppConfig = toml::from_str("").unwrap();
        assert_eq!(old.image_adjustments, ImageAdjustments::default());
        let partial: ImageAdjustments = toml::from_str("invert = true").unwrap();
        assert!(!partial.auto_color);
        assert!(partial.invert);
        assert_eq!(partial.brightness, 0);
        assert_eq!(partial.gamma, 0);
        assert_eq!(partial.sharpening, 0);
        let mut out_of_range: AppConfig = toml::from_str(
            "[image_adjustments]\nbrightness = 200\ncontrast = -200\nsaturation = 101\ngamma = -101\nwarmth = 120\nsharpening = -5",
        )
        .unwrap();
        out_of_range.normalize();
        assert_eq!(out_of_range.image_adjustments.brightness, 100);
        assert_eq!(out_of_range.image_adjustments.contrast, -100);
        assert_eq!(out_of_range.image_adjustments.saturation, 100);
        assert_eq!(out_of_range.image_adjustments.gamma, -100);
        assert_eq!(out_of_range.image_adjustments.warmth, 100);
        assert_eq!(out_of_range.image_adjustments.sharpening, 0);
    }

    #[test]
    fn text_font_and_arrow_key_preferences_round_trip() {
        let config = AppConfig {
            system_font_family: Some("Noto Sans CJK JP".to_string()),
            arrow_keys_follow_reading_direction: false,
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).expect("settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("settings deserialize");

        assert_eq!(
            restored.system_font_family.as_deref(),
            Some("Noto Sans CJK JP")
        );
        assert!(!restored.arrow_keys_follow_reading_direction);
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
    fn highlight_override_round_trips_and_applies_to_every_appearance() {
        let mut config = AppConfig {
            highlight_color: Some(egui::Color32::from_rgb(12, 34, 56)),
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(restored.highlight_color, config.highlight_color);

        let context = egui::Context::default();
        for appearance in [
            Appearance::System,
            Appearance::Light,
            Appearance::Dark,
            Appearance::Oled,
            Appearance::Custom,
        ] {
            config.appearance = appearance;
            config.apply_appearance(&context);
            assert_eq!(
                selection_highlight_color(&context),
                config.highlight_color.unwrap()
            );
            for theme in [egui::Theme::Light, egui::Theme::Dark] {
                assert_eq!(
                    context.style_of(theme).visuals.selection.stroke.color,
                    config.highlight_color.unwrap()
                );
            }
        }
        assert_eq!(
            toml::from_str::<AppConfig>("").unwrap().highlight_color,
            None
        );
    }

    #[test]
    fn custom_appearance_round_trips_and_applies_colors() {
        let mut config = AppConfig {
            appearance: Appearance::Custom,
            custom_theme: egui::Visuals::light(),
            ..AppConfig::default()
        };
        config.custom_theme.panel_fill = egui::Color32::from_rgb(12, 34, 56);
        config.custom_theme.widgets.hovered.fg_stroke.color = egui::Color32::from_rgb(34, 56, 78);
        config.custom_theme.selection.bg_fill = egui::Color32::from_rgb(45, 67, 89);
        config.custom_theme.selection.stroke.color = egui::Color32::from_rgb(98, 76, 54);

        let serialized = toml::to_string(&config).expect("custom settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("custom settings deserialize");
        assert_eq!(restored, config);

        let context = egui::Context::default();
        restored.apply_appearance(&context);
        assert_eq!(context.theme(), egui::Theme::Light);
        assert_eq!(
            context.style_of(egui::Theme::Light).visuals,
            config.custom_theme
        );
        assert_eq!(
            selection_highlight_color(&context),
            config.custom_theme.selection.stroke.color
        );
    }

    #[test]
    fn leaving_custom_appearance_restores_defaults_and_keeps_custom_colors() {
        let context = egui::Context::default();
        let mut config = AppConfig {
            appearance: Appearance::Custom,
            ..AppConfig::default()
        };
        config.custom_theme.panel_fill = egui::Color32::RED;
        config.custom_theme.selection.stroke.color = egui::Color32::GREEN;
        config.apply_appearance(&context);

        config.appearance = Appearance::System;
        config.apply_appearance(&context);
        assert_eq!(
            context.style_of(egui::Theme::Dark).visuals,
            egui::Visuals::dark()
        );
        assert_eq!(
            context.style_of(egui::Theme::Light).visuals,
            egui::Visuals::light()
        );
        assert_eq!(
            selection_highlight_color(&context),
            egui::Color32::LIGHT_BLUE
        );

        config.appearance = Appearance::Custom;
        config.apply_appearance(&context);
        assert_eq!(
            context.style_of(egui::Theme::Dark).visuals.panel_fill,
            egui::Color32::RED
        );
        assert_eq!(selection_highlight_color(&context), egui::Color32::GREEN);
    }

    #[test]
    fn oled_appearance_round_trips_and_uses_dark_theme_preference() {
        let config = AppConfig {
            appearance: Appearance::Oled,
            ..AppConfig::default()
        };
        let serialized = toml::to_string(&config).expect("settings serialize");
        let restored: AppConfig = toml::from_str(&serialized).expect("settings deserialize");

        assert_eq!(restored.appearance, Appearance::Oled);
        assert_eq!(
            restored.appearance.theme_preference(&restored.custom_theme),
            egui::ThemePreference::Dark
        );
    }

    #[test]
    fn oled_and_dark_apply_distinct_visuals_and_dark_restores_after_oled() {
        let context = egui::Context::default();
        Appearance::Oled.apply(&context, &egui::Visuals::dark());
        let oled = context.style_of(egui::Theme::Dark).visuals.clone();
        assert_eq!(oled.panel_fill, egui::Color32::BLACK);
        assert_eq!(oled.window_fill, egui::Color32::BLACK);

        Appearance::Dark.apply(&context, &egui::Visuals::dark());
        let dark = context.style_of(egui::Theme::Dark).visuals.clone();
        assert_eq!(dark, egui::Visuals::dark());
        assert_ne!(oled.panel_fill, dark.panel_fill);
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

    #[test]
    fn replacing_a_comic_path_updates_recent_and_bookmark_references() {
        let old = std::path::Path::new("C:\\Comics\\issue.rar");
        let new = std::path::Path::new("C:\\Comics\\issue.cbz");
        let mut config = AppConfig {
            recent_comics: vec![
                old.to_string_lossy().into_owned(),
                "C:\\Comics\\other.cbz".to_owned(),
                new.to_string_lossy().into_owned(),
            ],
            bookmarks: vec![old.to_string_lossy().into_owned()],
            ..AppConfig::default()
        };

        config.replace_comic_path(old, new);

        assert_eq!(
            config.recent_comics,
            vec![
                new.to_string_lossy().into_owned(),
                "C:\\Comics\\other.cbz".to_owned()
            ]
        );
        assert_eq!(config.bookmarks, vec![new.to_string_lossy().into_owned()]);
    }
}
