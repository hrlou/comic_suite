//! Application orchestration: owns reader state, draws the shared UI, and
//! applies actions returned by the reader modes.
//!
//! Archive operations, dialogs, export, and frame/runtime behavior are split
//! into sibling modules so mode rendering does not own application workflows.

mod actions;
mod archive;
mod dialogs;
mod export;
mod runtime;

use crate::modes::{
    FolderBrowserMode, HomeMode, ImageViewMode, ModeAction, ReaderMode, ThumbnailMode,
    home_mode::HomeAction,
};
use crate::prelude::*;

struct ComicExportProgress {
    completed_pages: usize,
    total_pages: usize,
    current_page: Option<usize>,
    network_bytes: u64,
    has_remote_pages: bool,
    result: Option<Result<(), String>>,
    conversion: Option<ConversionCompletion>,
    conversion_followup_processed: bool,
}

#[derive(Clone)]
struct ConversionCompletion {
    source_path: PathBuf,
    output_path: PathBuf,
    delete_source: bool,
}

/// The main application struct, holding all state.
pub struct CBZViewerApp {
    pub(crate) archive_path: Option<PathBuf>,
    pub(crate) archive: Option<Arc<Mutex<ImageArchive>>>,
    pub(crate) web_cache_monitor: Option<WebCacheMonitor>,
    pub(crate) filenames: Option<Vec<String>>,
    pub(crate) image_lru: SharedImageCache,
    pub(crate) current_page: usize,
    pub(crate) ui_logger: Arc<Mutex<UiLogger>>,
    pub(crate) image_view_mode: ImageViewMode,
    pub(crate) thumbnail_mode: ThumbnailMode,
    pub(crate) folder_browser: FolderBrowserMode,
    pub(crate) mode: ReaderMode,
    pub(crate) last_displayed_mode: ReaderMode,
    pub(crate) loading_pages: Arc<Mutex<HashSet<usize>>>,
    pub(crate) failed_pages: Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
    pub(crate) page_goto_box: String,
    pub(crate) manifest_editor_state: ManifestEditorState,
    pub(crate) open_editor_on_load: bool,
    pub(crate) show_settings: bool,
    pub(crate) show_about: bool,
    pub(crate) config: AppConfig,
    pub(crate) home_mode: HomeMode,
    pub(crate) on_goto_page: bool,
    pub(crate) on_new_comic: bool,
    pub(crate) on_open_comic: bool,
    pub(crate) on_open_folder: bool,
    pub(crate) on_save_image: bool,
    pub(crate) on_save_comic: bool,
    comic_export_progress: Option<Arc<Mutex<ComicExportProgress>>>,
    pub(crate) has_remote_pages: bool,
    pub(crate) total_pages: usize,
    pub(crate) new_page: Option<PathBuf>,
    pub(crate) show_debug_menu: bool,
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
            loading_pages: Arc::new(Mutex::new(HashSet::new())),
            failed_pages: Arc::new(Mutex::new(std::collections::HashMap::new())),
            page_goto_box: "1".to_string(),
            manifest_editor_state: ManifestEditorState::default(),
            open_editor_on_load: false,
            show_settings: false,
            show_about: false,
            config: AppConfig::default(),
            home_mode: HomeMode::default(),
            on_goto_page: false,
            on_new_comic: false,
            on_open_comic: false,
            on_open_folder: false,
            on_save_image: false,
            on_save_comic: false,
            comic_export_progress: None,
            has_remote_pages: false,
            total_pages: 0,
            new_page: None,
            show_debug_menu: false,
            slideshow_mode: false,
            slideshow_last_tick: std::time::Instant::now(),
            slideshow_interval_secs: 5.0, // Default slideshow interval
            show_slideshow_interval_popup: false, // Initialize the popup control field
        }
    }
}

impl CBZViewerApp {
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
        app.config.appearance.apply(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(app.config.ui_scale);
        app.image_view_mode.right_to_left = app.config.right_to_left;
        app.slideshow_interval_secs = app.config.slideshow_interval_secs;
        app.folder_browser = FolderBrowserMode::new(
            app.config
                .last_folder_directory
                .as_deref()
                .map(std::path::Path::new),
        );
        if let Some(path) = path {
            let _ = futures::executor::block_on(app.load_new_file(path));
        }
        #[cfg(feature = "7z")]
        {
            if let Ok(mut logger) = app.ui_logger.lock() {
                logger.warn("7z archives are supported, however, it involves an external tool extracting files to a temporary directory.", Some(10));
            }
        }
        Ok(app)
    }

    pub(crate) fn show_reader_mode(&mut self, ctx: &egui::Context) {
        if self.mode == ReaderMode::Home {
            match self
                .home_mode
                .show(ctx, &mut self.config, Arc::clone(&self.ui_logger))
            {
                HomeAction::None => {}
                HomeAction::OpenComic => self.on_open_comic = true,
                HomeAction::OpenFolder => self.on_open_folder = true,
                HomeAction::BrowseFolders => self.mode = ReaderMode::FolderBrowser,
                HomeAction::OpenRecent(path) => self.new_page = Some(path),
                HomeAction::OpenBookmark(path) => self.open_bookmark_path(path),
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

        let action = match self.mode {
            ReaderMode::Home => ModeAction::None,
            ReaderMode::ImageView => self.image_view_mode.show(
                ctx,
                self.image_lru.clone(),
                self.current_page,
                self.total_pages,
                self.config.arrow_keys_follow_reading_direction,
            ),
            ReaderMode::ThumbnailGrid => {
                let source = crate::modes::thumbnail_mode::ThumbnailSource {
                    archive: self.archive.clone(),
                    filenames: self.filenames.clone().map(Arc::new),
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
                        .show(ctx, self.current_page, self.total_pages, source);
                self.current_page = selected_page;
                action
            }
            ReaderMode::FolderBrowser => ModeAction::None,
            ReaderMode::ComicEditor => ModeAction::None,
        };

        match action {
            ModeAction::None => {}
            ModeAction::PreviousPage => self.goto_prev_page(),
            ModeAction::NextPage => self.goto_next_page(),
            ModeAction::ShowThumbnails => self.mode = ReaderMode::ThumbnailGrid,
            ModeAction::ShowFolderBrowser => self.mode = ReaderMode::FolderBrowser,
            ModeAction::ShowImage => self.mode = ReaderMode::ImageView,
            ModeAction::SelectPage(page) => {
                self.goto_page(page);
                self.mode = ReaderMode::ImageView;
            }
        }
    }
}
