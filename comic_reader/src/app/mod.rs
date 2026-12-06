//! Application orchestration: owns reader state, draws the shared UI, and
//! applies actions returned by the reader modes.
//!
//! Archive operations, dialogs, export, and frame/runtime behavior are split
//! into sibling modules so mode rendering does not own application workflows.

mod actions;
mod archive;
mod dialogs;
mod export;
mod move_comic;
mod runtime;

use crate::modes::{
    FolderBrowserMode, HomeMode, ImageViewMode, ModeAction, PluginSearchAction, PluginSearchMode,
    ReaderMode, ThumbnailMode, home_mode::HomeAction,
};
use crate::plugins::PluginManager;
use crate::prelude::*;

struct ComicExportProgress {
    output_path: PathBuf,
    completed_pages: usize,
    total_pages: usize,
    current_page: Option<usize>,
    network_bytes: u64,
    has_remote_pages: bool,
    result: Option<Result<(), String>>,
    conversion: Option<ConversionCompletion>,
    conversion_followup_processed: bool,
}

struct ComicExportJob {
    archive: Arc<Mutex<ImageArchive>>,
    filenames: Arc<Vec<String>>,
    spread_settings: export::SpreadExportSettings,
    output_path: PathBuf,
    has_remote_pages: bool,
}

#[derive(Clone)]
struct ConversionCompletion {
    source_path: PathBuf,
    output_path: PathBuf,
    delete_source: bool,
}

struct InspectionReturnState {
    current_page: usize,
    double_page_mode: bool,
}

struct PendingArchiveLoad {
    path: PathBuf,
    open_editor: bool,
    receiver: std::sync::mpsc::Receiver<Result<(ImageArchive, Vec<String>), AppError>>,
}

struct PendingComicMove {
    source: PathBuf,
    destination: PathBuf,
    page: usize,
    mode: ReaderMode,
    receiver: std::sync::mpsc::Receiver<Result<(), String>>,
}

struct MoveReload {
    path: PathBuf,
    page: usize,
    mode: ReaderMode,
}

/// The main application struct, holding all state.
pub struct CBZViewerApp {
    pub(crate) archive_path: Option<PathBuf>,
    pub(crate) archive: Option<Arc<Mutex<ImageArchive>>>,
    pub(crate) web_cache_monitor: Option<WebCacheMonitor>,
    pub(crate) filenames: Option<Arc<Vec<String>>>,
    pub(crate) image_lru: SharedImageCache,
    pub(crate) current_page: usize,
    pub(crate) ui_logger: Arc<Mutex<UiLogger>>,
    pub(crate) image_view_mode: ImageViewMode,
    pub(crate) thumbnail_mode: ThumbnailMode,
    pub(crate) folder_browser: FolderBrowserMode,
    pub(crate) mode: ReaderMode,
    pub(crate) last_displayed_mode: ReaderMode,
    pub(crate) last_view_was_grid: bool,
    inspection_return: Option<InspectionReturnState>,
    pub(crate) loading_pages: Arc<Mutex<HashSet<usize>>>,
    pub(crate) failed_pages: Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
    pub(crate) page_goto_box: String,
    pub(crate) manifest_editor_state: ManifestEditorState,
    pub(crate) pending_editor_navigation: Option<ReaderMode>,
    pub(crate) open_editor_on_load: bool,
    pub(crate) settings_return_mode: ReaderMode,
    pending_settings_action: Option<dialogs::PendingSettingsAction>,
    pub(crate) rebinding_control: Option<crate::controls::ControlAction>,
    pub(crate) control_binding_error: Option<String>,
    pub(crate) show_about: bool,
    pub(crate) config: AppConfig,
    pub(crate) home_mode: HomeMode,
    plugin_manager: Option<PluginManager>,
    plugin_search: Option<PluginSearchMode>,
    plugin_result_active: bool,
    pub(crate) on_goto_page: bool,
    pub(crate) on_new_comic: bool,
    pub(crate) on_open_comic: bool,
    pub(crate) on_open_folder: bool,
    pub(crate) on_save_image: bool,
    pub(crate) on_save_comic: bool,
    pub(crate) on_move_comic: bool,
    pending_comic_move: Option<PendingComicMove>,
    move_reload: Option<MoveReload>,
    comic_export_progress: Option<Arc<Mutex<ComicExportProgress>>>,
    comic_export_queue: std::collections::VecDeque<ComicExportJob>,
    comic_export_results: Vec<(PathBuf, Result<(), String>)>,
    pub(crate) has_remote_pages: bool,
    pub(crate) total_pages: usize,
    pub(crate) new_page: Option<PathBuf>,
    pending_archive_load: Option<PendingArchiveLoad>,
    pub(crate) show_diagnostics: bool,
    pub(crate) show_message_log: bool,
    pub(crate) cover_cache_inspection:
        Option<Result<crate::cache::thumbnail_cache::CacheStats, String>>,
    pub(crate) slideshow_mode: bool,
    pub(crate) slideshow_last_tick: std::time::Instant,
    pub(crate) slideshow_interval_secs: f32,
    pub(crate) show_slideshow_interval_popup: bool,
}

impl Default for CBZViewerApp {
    fn default() -> Self {
        Self {
            archive_path: None,
            archive: None,
            web_cache_monitor: None,
            filenames: None,
            image_lru: new_image_cache(CACHE_SIZE),
            current_page: 0,
            ui_logger: Arc::new(Mutex::new(UiLogger::new())),
            image_view_mode: ImageViewMode::new(),
            thumbnail_mode: ThumbnailMode::new(),
            folder_browser: FolderBrowserMode::new(None),
            mode: ReaderMode::Home,
            last_displayed_mode: ReaderMode::Home,
            last_view_was_grid: false,
            inspection_return: None,
            loading_pages: Arc::new(Mutex::new(HashSet::new())),
            failed_pages: Arc::new(Mutex::new(std::collections::HashMap::new())),
            page_goto_box: "1".to_string(),
            manifest_editor_state: ManifestEditorState::default(),
            pending_editor_navigation: None,
            open_editor_on_load: false,
            settings_return_mode: ReaderMode::Home,
            pending_settings_action: None,
            rebinding_control: None,
            control_binding_error: None,
            show_about: false,
            config: AppConfig::default(),
            home_mode: HomeMode::default(),
            plugin_manager: None,
            plugin_search: None,
            plugin_result_active: false,
            on_goto_page: false,
            on_new_comic: false,
            on_open_comic: false,
            on_open_folder: false,
            on_save_image: false,
            on_save_comic: false,
            on_move_comic: false,
            pending_comic_move: None,
            move_reload: None,
            comic_export_progress: None,
            comic_export_queue: std::collections::VecDeque::new(),
            comic_export_results: Vec::new(),
            has_remote_pages: false,
            total_pages: 0,
            new_page: None,
            pending_archive_load: None,
            show_diagnostics: false,
            show_message_log: false,
            cover_cache_inspection: None,
            slideshow_mode: false,
            slideshow_last_tick: std::time::Instant::now(),
            slideshow_interval_secs: 5.0, // Default slideshow interval
            show_slideshow_interval_popup: false, // Initialize the popup control field
        }
    }
}

impl CBZViewerApp {
    pub(crate) fn remember_reader_view(&mut self) {
        match self.mode {
            ReaderMode::ImageView => self.last_view_was_grid = false,
            ReaderMode::ThumbnailGrid => self.last_view_was_grid = true,
            _ => {}
        }
    }

    pub(crate) fn can_save_current_page(&self) -> bool {
        matches!(self.mode, ReaderMode::ImageView | ReaderMode::ThumbnailGrid)
            && self.archive.is_some()
            && self
                .filenames
                .as_ref()
                .is_some_and(|filenames| filenames.get(self.current_page).is_some())
    }

    pub(crate) fn can_save_editor_changes(&self) -> bool {
        self.mode == ReaderMode::ComicEditor
            && self.archive.is_some()
            && !self.manifest_editor_state.has_open_dialog()
    }

    pub(crate) fn can_export_comic(&self) -> bool {
        self.archive.is_some()
            && self.filenames.is_some()
            && !self.archive_loading()
            && !self.manifest_editor_state.has_open_dialog()
            && self.mode != ReaderMode::Settings
    }

    pub(crate) fn can_move_comic(&self) -> bool {
        self.can_export_comic()
            && self.comic_export_progress.is_none()
            && self.comic_export_queue.is_empty()
            && !self.manifest_editor_state.has_unsaved_changes()
            && self
                .archive_path
                .as_ref()
                .is_some_and(|path| path.is_file())
    }

    pub(crate) fn archive_loading(&self) -> bool {
        self.pending_archive_load.is_some()
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.mode == ReaderMode::Settings {
            self.mode = self.settings_return_mode;
            self.pending_settings_action = None;
            self.rebinding_control = None;
            self.control_binding_error = None;
        } else {
            self.settings_return_mode = self.mode;
            self.mode = ReaderMode::Settings;
        }
    }

    pub(crate) fn inspect_editor_page(&mut self, page: usize, second_page: Option<usize>) {
        self.inspection_return = Some(InspectionReturnState {
            current_page: self.current_page,
            double_page_mode: self.image_view_mode.double_page_mode,
        });
        self.current_page = page;
        self.image_view_mode.double_page_mode = false;
        self.image_view_mode.inspection_pair = second_page.map(|second| (page, second));
        self.image_view_mode.on_page_changed();
        self.mode = ReaderMode::ImageView;
    }

    fn return_from_inspection_on_back(&mut self, ctx: &egui::Context) -> bool {
        if self.mode != ReaderMode::ImageView
            || self.inspection_return.is_none()
            || ctx.egui_wants_keyboard_input()
            || !self
                .config
                .controls
                .consume(ctx, crate::controls::ControlAction::Back)
        {
            return false;
        }
        let Some(previous) = self.inspection_return.take() else {
            return false;
        };
        self.current_page = previous.current_page;
        self.image_view_mode.double_page_mode = previous.double_page_mode;
        self.image_view_mode.inspection_pair = None;
        self.image_view_mode.on_page_changed();
        self.mode = ReaderMode::ComicEditor;
        true
    }

    /// Create a new app instance from a given archive path.
    pub fn new(cc: &CreationContext, path: Option<PathBuf>) -> Result<Self, AppError> {
        let mut app = Self::default();
        match AppConfig::load() {
            Ok(config) => app.config = config,
            Err(error) => {
                if let Ok(mut logger) = app.ui_logger.lock() {
                    logger.warn(format!("Using default settings: {error}"), None);
                }
            }
        }
        if let Err(error) =
            crate::ui::setup_fonts(&cc.egui_ctx, app.config.system_font_family.as_deref())
        {
            if let Ok(mut logger) = app.ui_logger.lock() {
                logger.warn(format!("Could not load selected text font: {error}"), None);
            }
            crate::ui::setup_fonts(&cc.egui_ctx, None).map_err(AppError::Other)?;
        }
        app.config.apply_appearance(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(app.config.ui_scale);
        app.image_view_mode.right_to_left = app.config.right_to_left;
        app.slideshow_interval_secs = app.config.slideshow_interval_secs;
        app.folder_browser = FolderBrowserMode::new(
            app.config
                .last_folder_directory
                .as_deref()
                .map(std::path::Path::new),
        );
        if let Ok(plugin_manager) = PluginManager::load() {
            app.home_mode.set_plugins(plugin_manager.plugins().to_vec());
            app.plugin_manager = Some(plugin_manager);
        }
        if let Some(path) = path {
            app.new_page = Some(path);
        }
        #[cfg(feature = "7z")]
        {
            if let Ok(mut logger) = app.ui_logger.lock() {
                logger.warn("7z archives are supported, however, it involves an external tool extracting files to a temporary directory.", Some(10));
            }
        }
        Ok(app)
    }

    pub(crate) fn plugin_mode_available(&self) -> bool {
        self.plugin_search.is_some()
    }

    pub(crate) fn show_reader_mode(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        if self.mode == ReaderMode::Plugin {
            if let Some(plugin_search) = &mut self.plugin_search {
                match plugin_search.show(ui, ctx) {
                    PluginSearchAction::None => {}
                    PluginSearchAction::Back => {
                        self.plugin_search = None;
                        self.plugin_result_active = false;
                        self.mode = ReaderMode::Home;
                    }
                    PluginSearchAction::Open { plugin, result } => {
                        match crate::plugins::materialize_result(&plugin, &result) {
                            Ok(path) => {
                                self.new_page = Some(path);
                                self.plugin_result_active = true;
                                self.mode = ReaderMode::ThumbnailGrid;
                            }
                            Err(error) => {
                                if let Ok(mut logger) = self.ui_logger.lock() {
                                    logger.error(error, None);
                                }
                            }
                        }
                    }
                }
            } else {
                self.mode = ReaderMode::Home;
            }
            return;
        }
        if self.return_from_inspection_on_back(ctx) {
            self.display_manifest_editor(ui);
            return;
        }
        if self.mode == ReaderMode::Home {
            match self
                .home_mode
                .show(ui, &mut self.config, Arc::clone(&self.ui_logger))
            {
                HomeAction::None => {}
                HomeAction::OpenComic => self.on_open_comic = true,
                HomeAction::OpenFolder => self.on_open_folder = true,
                HomeAction::BrowseFolders => self.mode = ReaderMode::FolderBrowser,
                HomeAction::OpenRecent(path) => self.new_page = Some(path),
                HomeAction::OpenBookmark(path) => self.open_bookmark_path(path),
                HomeAction::OpenPlugin(plugin) => {
                    let plugin_manager = self
                        .plugin_manager
                        .clone()
                        .or_else(|| PluginManager::load().ok());
                    if let Some(plugin_manager) = plugin_manager {
                        self.home_mode.set_active_plugin(Some(plugin.name.clone()));
                        self.plugin_search =
                            Some(PluginSearchMode::new(plugin, plugin_manager.clone()));
                        self.plugin_manager = Some(plugin_manager);
                        self.plugin_result_active = false;
                    } else if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.error("Could not load the selected plugin.".to_owned(), None);
                    }
                }
            }
            return;
        }

        if self.mode == ReaderMode::ImageView && self.image_view_mode.double_page_mode {
            let aligned_page = self.image_view_mode.spread_start(self.current_page);
            if aligned_page != self.current_page {
                self.current_page = aligned_page;
                self.image_view_mode.on_page_changed();
            }
        }

        self.image_view_mode
            .texture_cache
            .set_adjustments(self.config.image_adjustments);
        let action = match self.mode {
            ReaderMode::Home => ModeAction::None,
            ReaderMode::ImageView => self.image_view_mode.show(
                ui,
                self.image_lru.clone(),
                self.current_page,
                self.total_pages,
                self.config.arrow_keys_follow_reading_direction,
                self.config.zoom_sensitivity,
            ),
            ReaderMode::ThumbnailGrid => {
                let source = crate::modes::thumbnail_mode::ThumbnailSource {
                    archive: self.archive.clone(),
                    filenames: self.filenames.clone(),
                    image_lru: self.image_lru.clone(),
                    loading_pages: self.loading_pages.clone(),
                    right_to_left: self.image_view_mode.right_to_left,
                    dual_page_mode: self.image_view_mode.double_page_mode,
                    spread_mode: self.image_view_mode.spread_mode,
                    aligned_spreads: self.image_view_mode.aligned_spreads.clone(),
                    custom_spreads: self.image_view_mode.custom_spreads.clone(),
                };
                let (selected_page, action) =
                    self.thumbnail_mode
                        .show(ui, self.current_page, self.total_pages, source);
                self.current_page = selected_page;
                action
            }
            ReaderMode::FolderBrowser => ModeAction::None,
            ReaderMode::ComicEditor => ModeAction::None,
            ReaderMode::Settings => ModeAction::None,
            ReaderMode::Plugin => ModeAction::None,
        };

        match action {
            ModeAction::None => {}
            ModeAction::PreviousPage => self.goto_prev_page(),
            ModeAction::NextPage => self.goto_next_page(),
            ModeAction::ShowThumbnails => self.mode = ReaderMode::ThumbnailGrid,
            ModeAction::ShowFolderBrowser => {
                if self.plugin_result_active && self.mode == ReaderMode::ThumbnailGrid {
                    self.mode = ReaderMode::Plugin;
                } else {
                    self.mode = ReaderMode::FolderBrowser;
                }
            }
            ModeAction::ShowImage => self.mode = ReaderMode::ImageView,
            ModeAction::SelectPage(page) => {
                self.goto_page(page);
                self.mode = ReaderMode::ImageView;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_bars_wrap_and_do_not_reserve_an_empty_bottom_bar() {
        fn available(mode: ReaderMode, width: f32, has_comic: bool) -> egui::Rect {
            let ctx = egui::Context::default();
            let mut app = CBZViewerApp::default();
            if has_comic {
                app.archive_path = Some("comic.cbz".into());
            }
            app.mode = mode;
            app.total_pages = 2;
            app.filenames = Some(Arc::new(vec!["1.png".into(), "2.png".into()]));
            let mut remaining = egui::Rect::NOTHING;
            for _ in 0..2 {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 600.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        app.display_top_bar(ui);
                        app.display_bottom_bar(ui);
                        remaining = ui.available_rect_before_wrap();
                    },
                )
                .drop_without_applying_deltas();
            }
            remaining
        }

        let home = available(ReaderMode::Home, 800.0, true);
        let reader = available(ReaderMode::ImageView, 800.0, true);
        let narrow = available(ReaderMode::ImageView, 320.0, true);
        assert!(reader.max.y < home.max.y);
        assert!(reader.min.y < 40.0, "wide toolbar should fit on one row");
        assert!(narrow.min.y > reader.min.y);
        assert!(
            narrow.max.y < reader.max.y,
            "narrow={narrow:?} reader={reader:?}"
        );
        assert!(narrow.height() > 0.0);
        for width in [240.0, 320.0, 500.0, 599.0, 600.0, 800.0] {
            for has_comic in [false, true] {
                let area = available(ReaderMode::Home, width, has_comic);
                assert!(
                    area.min.y < 150.0,
                    "toolbar occupies the window: {width} {has_comic} {area:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn root_panels_render_in_home_settings_and_folder_modes() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        let directory = tempfile::tempdir().unwrap();
        app.folder_browser = FolderBrowserMode::new(Some(directory.path()));
        app.total_pages = 1;
        app.filenames = Some(Arc::new(vec!["page.png".to_owned()]));
        for mode in [
            ReaderMode::Home,
            ReaderMode::Settings,
            ReaderMode::FolderBrowser,
            ReaderMode::ImageView,
            ReaderMode::ThumbnailGrid,
        ] {
            app.mode = mode;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                app.display_top_bar(ui);
                app.display_bottom_bar(ui);
                match mode {
                    ReaderMode::Home | ReaderMode::ImageView | ReaderMode::ThumbnailGrid => {
                        app.show_reader_mode(ui)
                    }
                    ReaderMode::Settings => app.show_settings(ui),
                    ReaderMode::FolderBrowser => app.display_folder_browser(ui),
                    _ => unreachable!(),
                }
            })
            .drop_without_applying_deltas();
        }
    }

    #[test]
    fn custom_appearance_settings_render_without_changing_the_theme() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::Settings;
        app.config.appearance = crate::config::Appearance::Custom;
        app.config.custom_theme.selection.stroke.color = egui::Color32::GREEN;
        app.config.apply_appearance(&ctx);
        let previous = app.config.clone();

        ctx.run_ui(egui::RawInput::default(), |ui| app.show_settings(ui))
            .drop_without_applying_deltas();

        assert_eq!(app.config, previous);
        assert_eq!(
            crate::config::selection_highlight_color(&ctx),
            egui::Color32::GREEN
        );
    }

    #[test]
    fn settings_returns_to_previous_mode_and_preserves_inspection() {
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.inspect_editor_page(2, None);
        app.toggle_settings();
        assert_eq!(app.mode, ReaderMode::Settings);
        app.toggle_settings();
        assert_eq!(app.mode, ReaderMode::ImageView);
        let ctx = egui::Context::default();
        ctx.run_pass(escape_input(), |ctx| {
            assert!(app.return_from_inspection_on_back(ctx));
        })
        .drop_without_applying_deltas();
        assert_eq!(app.mode, ReaderMode::ComicEditor);
    }

    #[test]
    fn remapped_back_key_returns_from_inspection() {
        let mut app = CBZViewerApp::default();
        app.config
            .controls
            .assign(
                crate::controls::ControlAction::Back,
                egui::Key::B,
                egui::Modifiers::NONE,
            )
            .unwrap();
        app.mode = ReaderMode::ComicEditor;
        app.inspect_editor_page(2, None);
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::B,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_pass(input, |ctx| {
            assert!(app.return_from_inspection_on_back(ctx));
            assert!(!ctx.input(|input| input.key_pressed(egui::Key::B)));
        })
        .drop_without_applying_deltas();
        assert_eq!(app.mode, ReaderMode::ComicEditor);
    }

    fn escape_input() -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn escape_returns_from_inspection_and_restores_reader_state() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.current_page = 3;
        app.image_view_mode.double_page_mode = true;
        app.inspect_editor_page(7, Some(8));
        assert_eq!(app.mode, ReaderMode::ImageView);
        assert_eq!(app.current_page, 7);
        assert!(!app.image_view_mode.double_page_mode);
        assert_eq!(app.image_view_mode.paired_page(7, 9), Some(8));

        ctx.run_pass(escape_input(), |ctx| {
            assert!(app.return_from_inspection_on_back(ctx));
            assert!(!ctx.input(|input| input.key_pressed(egui::Key::Escape)));
        })
        .drop_without_applying_deltas();

        assert_eq!(app.mode, ReaderMode::ComicEditor);
        assert_eq!(app.current_page, 3);
        assert!(app.image_view_mode.double_page_mode);
        assert!(app.image_view_mode.inspection_pair.is_none());
        assert!(app.inspection_return.is_none());
    }

    #[test]
    fn escape_in_normal_reader_remains_available_to_image_view() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ImageView;

        ctx.run_pass(escape_input(), |ctx| {
            assert!(!app.return_from_inspection_on_back(ctx));
            assert!(ctx.input(|input| input.key_pressed(egui::Key::Escape)));
        })
        .drop_without_applying_deltas();

        assert_eq!(app.mode, ReaderMode::ImageView);
    }
}
