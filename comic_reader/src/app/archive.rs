//! Opens archives, navigates pages, and schedules page loading.

use super::CBZViewerApp;
use crate::modes::CustomSpreadLayout;
use crate::prelude::*;

impl CBZViewerApp {
    pub(crate) fn goto_prev_page(&mut self) {
        if self.current_page == 0 {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("Already at the first page, cannot go back.", None);
            }
            return;
        }
        let new_page = if self.image_view_mode.double_page_mode {
            match self.image_view_mode.spread_mode {
                SpreadMode::Aligned => previous_spread_start(
                    &self.image_lru,
                    self.current_page,
                    &self.image_view_mode.aligned_spreads,
                    true,
                ),
                SpreadMode::Custom => previous_spread_start(
                    &self.image_lru,
                    self.current_page,
                    &self.image_view_mode.custom_spreads,
                    false,
                ),
            }
        } else {
            self.current_page - 1
        };
        self.goto_page(new_page);
    }

    pub(crate) fn goto_next_page(&mut self) {
        let step = if self.image_view_mode.double_page_mode {
            match self.image_view_mode.spread_mode {
                SpreadMode::Aligned
                    if has_matching_next_page(
                        &self.image_lru,
                        self.current_page,
                        self.total_pages,
                        &self.image_view_mode.aligned_spreads,
                    ) =>
                {
                    2
                }
                SpreadMode::Custom
                    if self
                        .image_view_mode
                        .custom_spreads
                        .has_pair_start(self.current_page) =>
                {
                    if has_static_pair(&self.image_lru, self.current_page, self.total_pages) {
                        2
                    } else {
                        1
                    }
                }
                _ => 1,
            }
        } else {
            1
        };
        let new_page = self.current_page + step;
        self.goto_page(new_page);
    }

    pub(crate) fn goto_page(&mut self, page: usize) -> bool {
        if let Some(filenames) = &self.filenames {
            let total_pages = filenames.len();
            if page >= total_pages {
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.warn(
                        format!("Requested page {} is out of bounds.", page + 1),
                        None,
                    );
                }

                return false;
            }
            self.current_page = if self.image_view_mode.double_page_mode {
                self.image_view_mode.spread_start(page)
            } else {
                page
            };
            self.on_page_changed();
            let resume_page = resume_page_after_reading(page, total_pages);
            if let Some(path) = &self.archive_path
                && let Err(error) = crate::cache::resume_cache::save(path, resume_page)
                && let Ok(mut logger) = self.ui_logger.lock()
            {
                logger.warn(format!("Could not save reading position: {error}"), None);
            }
            true
        } else {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("No filenames available to go to specific page.", None);
            }
            false
        }
    }

    pub(crate) async fn load_new_file(&mut self, path: PathBuf) -> Result<(), AppError> {
        // Reset self to default values, but keep the logger and context if needed
        let mut new_self = Self::default();

        // Optionally preserve logger or other fields if needed
        new_self.ui_logger = Arc::clone(&self.ui_logger);
        new_self.config = self.config.clone();
        new_self.home_mode = self.home_mode.clone();
        new_self.home_mode.clear_memory_cache();
        new_self.folder_browser = self.folder_browser.clone();
        new_self.show_settings = self.show_settings;
        new_self.show_about = self.show_about;
        new_self.open_editor_on_load = self.open_editor_on_load;
        new_self.image_view_mode.double_page_mode = false;
        new_self.slideshow_interval_secs = self.config.slideshow_interval_secs;

        let archive = ImageArchive::process_with_web_cache(&path, false).await?;

        let archive = Arc::new(Mutex::new(archive));
        if let Ok(guard) = archive.lock() {
            let filenames = guard.list_images();
            new_self.image_view_mode.custom_spreads =
                CustomSpreadLayout::from_manifest(&filenames, &guard.manifest.pages);
            new_self.has_remote_pages = guard.manifest.has_remote_pages();
            new_self.web_cache_monitor = guard.backend.web_cache_monitor();
            apply_reading_settings(
                &mut new_self.image_view_mode,
                guard.manifest.reading,
                self.config.right_to_left,
            );
            new_self.image_view_mode.aligned_spreads = CustomSpreadLayout::from_alignment(
                &filenames,
                new_self.image_view_mode.spread_alignment,
            );
            new_self.filenames = Some(filenames);
        }
        new_self.archive_path = Some(path.clone());
        new_self.total_pages = new_self.filenames.as_ref().map_or(0, |f| f.len());
        new_self.archive = Some(Arc::clone(&archive));
        new_self.thumbnail_mode.thumb_semaphore =
            Arc::new(tokio::sync::Semaphore::new(if new_self.has_remote_pages {
                2
            } else {
                8
            }));
        new_self.image_lru = new_image_cache(CACHE_SIZE);
        new_self.current_page = match crate::cache::resume_cache::load(&path) {
            Ok(Some(page)) if new_self.total_pages > 0 => page.min(new_self.total_pages - 1),
            Ok(Some(_)) | Ok(None) => 0,
            Err(error) => {
                if let Ok(mut logger) = new_self.ui_logger.lock() {
                    logger.warn(format!("Could not restore reading position: {error}"), None);
                }
                0
            }
        };
        if new_self.image_view_mode.double_page_mode {
            new_self.current_page = new_self.image_view_mode.spread_start(new_self.current_page);
        }
        new_self.mode = if new_self.open_editor_on_load {
            new_self.open_editor_on_load = false;
            crate::modes::ReaderMode::ComicEditor
        } else {
            crate::modes::ReaderMode::ImageView
        };
        new_self.config.record_recent_comic(&path);
        if let Err(error) = new_self.config.save() {
            if let Ok(mut logger) = new_self.ui_logger.lock() {
                logger.warn(
                    format!("Comic opened but recent list could not be saved: {error}"),
                    None,
                );
            }
        }

        // Move new_self's fields into self
        *self = new_self;

        Ok(())
    }

    pub(crate) fn on_page_changed(&mut self) {
        self.image_view_mode.on_page_changed();
    }

    pub(super) fn update_window_title(&self, ctx: &egui::Context) {
        // Set the window title based on the archive name or path
        if let Some(archive) = self.archive.as_ref() {
            let mut title = NAME.to_string();
            if let Ok(archive) = archive.try_lock() {
                if !archive.manifest.meta.title.is_empty()
                    && archive.manifest.meta.title != "Unknown"
                {
                    title = archive.manifest.meta.title.clone();
                    if !archive.manifest.meta.author.is_empty()
                        && archive.manifest.meta.author != "Unknown"
                    {
                        title = format!(
                            "{} - {}",
                            archive.manifest.meta.author, archive.manifest.meta.title
                        );
                    }
                } else if let Some(path) = &self.archive_path {
                    title = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(NAME)
                        .to_string();
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    pub(super) fn preload_images(
        &mut self,
        ctx: &egui::Context,
        archive: Arc<Mutex<ImageArchive>>,
    ) {
        let filenames = Arc::new(self.filenames.clone().unwrap_or_default());

        // Preload images for current view and next pages
        let mut pages_to_preload = vec![self.current_page];
        let current_page_is_remote = self
            .filenames
            .as_ref()
            .and_then(|filenames| filenames.get(self.current_page))
            .is_some_and(|source| crate::prelude::is_remote_source(source));
        let read_ahead = if current_page_is_remote {
            READ_AHEAD_WEB
        } else {
            READ_AHEAD
        };

        for offset in 1..=read_ahead {
            let next = self.current_page + offset;
            if next < self.total_pages {
                pages_to_preload.push(next);
            }
        }
        for &page in &pages_to_preload {
            let filenames = Arc::clone(&filenames);
            let archive = archive.clone();
            let image_lru = self.image_lru.clone();
            let loading_pages = self.loading_pages.clone();
            let failed_pages = self.failed_pages.clone();
            let ctx = ctx.clone();
            tokio::spawn(async move {
                let _ = load_image_async(
                    page,
                    filenames,
                    archive,
                    image_lru,
                    loading_pages,
                    failed_pages,
                    ctx,
                )
                .await;
            });
        }
    }
}

fn apply_reading_settings(
    image_view_mode: &mut crate::modes::ImageViewMode,
    reading: Option<ReadingSettings>,
    default_right_to_left: bool,
) {
    let reading = reading.unwrap_or_default();
    image_view_mode.double_page_mode = reading.dual_page_mode;
    image_view_mode.spread_mode = reading.spread_mode;
    image_view_mode.spread_alignment = reading.spread_alignment;
    image_view_mode.right_to_left = reading.right_to_left.unwrap_or(default_right_to_left);
}

fn resume_page_after_reading(page: usize, total_pages: usize) -> usize {
    if total_pages > 0 && page >= total_pages - 1 {
        0
    } else {
        page
    }
}

fn has_matching_next_page(
    image_lru: &SharedImageCache,
    current_page: usize,
    total_pages: usize,
    aligned_spreads: &CustomSpreadLayout,
) -> bool {
    if current_page + 1 >= total_pages || !aligned_spreads.has_pair_start(current_page) {
        return false;
    }
    has_matching_aligned_pair(image_lru, current_page, total_pages)
}

fn previous_spread_start(
    image_lru: &SharedImageCache,
    current_page: usize,
    spread_layout: &CustomSpreadLayout,
    require_same_resolution: bool,
) -> usize {
    let image_lru = image_lru.lock().unwrap();
    let mut page = 0;
    let mut previous = 0;
    while page < current_page {
        previous = page;
        if page + 1 < current_page
            && spread_layout.has_pair_start(page)
            && cached_pair(&image_lru, page, require_same_resolution)
        {
            page += 2;
        } else {
            page += 1;
        }
    }
    if page == current_page {
        previous
    } else {
        current_page.saturating_sub(1)
    }
}

fn has_static_pair(image_lru: &SharedImageCache, page: usize, total_pages: usize) -> bool {
    if page + 1 >= total_pages {
        return false;
    }
    let image_lru = image_lru.lock().unwrap();
    cached_pair(&image_lru, page, false)
}

fn has_matching_aligned_pair(
    image_lru: &SharedImageCache,
    page: usize,
    total_pages: usize,
) -> bool {
    if page + 1 >= total_pages {
        return false;
    }
    let image_lru = image_lru.lock().unwrap();
    cached_pair(&image_lru, page, true)
}

fn cached_pair(
    image_lru: &LruCache<usize, LoadedPage>,
    page: usize,
    require_same_resolution: bool,
) -> bool {
    let is_static = matches!(
        (image_lru.peek(&page), image_lru.peek(&(page + 1))),
        (Some(first), Some(second))
            if !matches!(
                &first.image,
                crate::cache::image_cache::PageImage::AnimatedGif { .. }
            ) && !matches!(
                &second.image,
                crate::cache::image_cache::PageImage::AnimatedGif { .. }
            )
    );
    is_static
        && (!require_same_resolution
            || matches!(
                (image_lru.peek(&page), image_lru.peek(&(page + 1))),
                (Some(first), Some(second))
                    if crate::modes::image_view::same_resolution(first, second)
            ))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_reading_settings, has_matching_next_page, previous_spread_start,
        resume_page_after_reading,
    };
    use crate::{
        CBZViewerApp,
        cache::new_image_cache,
        modes::{CustomSpreadLayout, ImageViewMode},
        prelude::{LoadedPage, PageMetadata, ReadingSettings, SpreadAlignment, SpreadMode},
    };
    use image::{DynamicImage, RgbaImage};

    #[test]
    fn archives_without_reading_preferences_open_in_single_page_mode() {
        let mut mode = ImageViewMode::new();
        apply_reading_settings(&mut mode, None, true);

        assert!(!mode.double_page_mode);
        assert!(mode.right_to_left);
    }

    #[test]
    fn manifest_reading_preferences_override_defaults() {
        let mut mode = ImageViewMode::new();
        apply_reading_settings(
            &mut mode,
            Some(ReadingSettings {
                dual_page_mode: true,
                spread_mode: SpreadMode::Aligned,
                spread_alignment: SpreadAlignment::Pages2And3,
                right_to_left: Some(false),
            }),
            true,
        );

        assert!(mode.double_page_mode);
        assert_eq!(mode.spread_mode, SpreadMode::Aligned);
        assert_eq!(mode.spread_alignment, SpreadAlignment::Pages2And3);
        assert!(!mode.right_to_left);
    }

    #[test]
    fn unspecified_manifest_direction_uses_the_persistent_default() {
        let mut mode = ImageViewMode::new();
        apply_reading_settings(
            &mut mode,
            Some(ReadingSettings {
                dual_page_mode: false,
                spread_mode: SpreadMode::Aligned,
                spread_alignment: SpreadAlignment::Pages1And2,
                right_to_left: None,
            }),
            true,
        );

        assert!(mode.right_to_left);
    }

    #[test]
    fn dual_page_navigation_pairs_only_matching_resolutions() {
        let cache = new_image_cache(8);
        let filenames = (1..=4)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let pages1_and2 =
            CustomSpreadLayout::from_alignment(&filenames, SpreadAlignment::Pages1And2);
        let pages2_and3 =
            CustomSpreadLayout::from_alignment(&filenames, SpreadAlignment::Pages2And3);
        {
            let mut cache = cache.lock().unwrap();
            cache.put(0, test_page(0, 100, 100));
            cache.put(1, test_page(1, 200, 100));
            cache.put(2, test_page(2, 200, 100));
            cache.put(3, test_page(3, 200, 100));
        }
        assert!(!has_matching_next_page(&cache, 0, 4, &pages1_and2));
        assert!(has_matching_next_page(&cache, 2, 4, &pages1_and2));
        assert_eq!(previous_spread_start(&cache, 2, &pages1_and2, true), 1);
        assert_eq!(previous_spread_start(&cache, 3, &pages1_and2, true), 2);
        assert!(!has_matching_next_page(&cache, 0, 4, &pages2_and3));
        assert!(has_matching_next_page(&cache, 1, 4, &pages2_and3));
        assert_eq!(previous_spread_start(&cache, 1, &pages2_and3, true), 0);
        assert_eq!(previous_spread_start(&cache, 3, &pages2_and3, true), 1);
    }

    #[test]
    fn dual_page_navigation_never_pairs_gif_pages() {
        let filenames = vec!["1.jpg".into(), "2.jpg".into()];
        let aligned_spreads =
            CustomSpreadLayout::from_alignment(&filenames, SpreadAlignment::Pages1And2);
        let cache = new_image_cache(4);
        {
            let mut cache = cache.lock().unwrap();
            let mut gif_page = test_page(0, 100, 100);
            gif_page.image = crate::cache::image_cache::PageImage::AnimatedGif {
                frames: Vec::new(),
                delays: Vec::new(),
                start_time: std::time::Instant::now(),
            };
            cache.put(0, gif_page);
            cache.put(1, test_page(1, 100, 100));
        }

        assert!(!has_matching_next_page(&cache, 0, 2, &aligned_spreads));
    }

    #[test]
    fn custom_page_navigation_uses_only_marked_pairs() {
        let filenames = (1..=5)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let mut app = CBZViewerApp::default();
        app.filenames = Some(filenames.clone());
        app.total_pages = filenames.len();
        app.image_view_mode.double_page_mode = true;
        app.image_view_mode.spread_mode = SpreadMode::Custom;
        app.image_view_mode.custom_spreads = CustomSpreadLayout::from_manifest(
            &filenames,
            &[PageMetadata {
                filename: "2.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            }],
        );
        app.image_lru = new_image_cache(8);
        {
            let mut image_lru = app.image_lru.lock().unwrap();
            for page in 0..filenames.len() {
                image_lru.put(page, test_page(page, 100, 100));
            }
        }

        app.goto_next_page();
        assert_eq!(app.current_page, 1);
        app.goto_next_page();
        assert_eq!(app.current_page, 3);
        app.goto_prev_page();
        assert_eq!(app.current_page, 1);
        app.goto_prev_page();
        assert_eq!(app.current_page, 0);
    }

    #[test]
    fn reaching_the_last_page_sets_the_resume_position_to_the_first_page() {
        assert_eq!(resume_page_after_reading(9, 10), 0);
        assert_eq!(resume_page_after_reading(8, 10), 8);
        assert_eq!(resume_page_after_reading(0, 1), 0);
        assert_eq!(resume_page_after_reading(0, 0), 0);
    }

    fn test_page(index: usize, width: u32, height: u32) -> LoadedPage {
        LoadedPage {
            image: crate::cache::image_cache::PageImage::Static(DynamicImage::ImageRgba8(
                RgbaImage::new(width, height),
            )),
            index,
            filename: format!("{index}.png"),
        }
    }
}
