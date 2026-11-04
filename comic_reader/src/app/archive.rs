//! Opens archives, navigates pages, and schedules page loading.

use super::CBZViewerApp;
use crate::prelude::*;

impl CBZViewerApp {
    pub(crate) fn goto_prev_page(&mut self) {
        if self.current_page == 0 {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("Already at the first page, cannot go back.", None);
            }
            return;
        }
        let step = page_step(self.image_view_mode.double_page_mode);
        let new_page = self.current_page.saturating_sub(step);
        self.goto_page(new_page);
    }

    pub(crate) fn goto_next_page(&mut self) {
        let step = page_step(self.image_view_mode.double_page_mode);
        let new_page = self.current_page + step;
        self.goto_page(new_page);
    }

    pub(crate) fn goto_page(&mut self, page: usize) -> bool {
        self.on_page_changed();
        if let Some(filenames) = &self.filenames {
            if page >= filenames.len() {
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.warn(
                        format!("Requested page {} is out of bounds.", page + 1),
                        None,
                    );
                }

                return false;
            }
            self.current_page = page;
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
        new_self.recent_cover_images = Arc::clone(&self.recent_cover_images);
        new_self.recent_cover_textures = std::mem::take(&mut self.recent_cover_textures);
        new_self.recent_cover_semaphore = Arc::clone(&self.recent_cover_semaphore);
        new_self.folder_browser = self.folder_browser.clone();
        new_self.show_settings = self.show_settings;
        new_self.show_about = self.show_about;
        new_self.image_view_mode.double_page_mode = self.config.double_page_mode;
        new_self.image_view_mode.right_to_left = self.config.right_to_left;
        new_self.slideshow_interval_secs = self.config.slideshow_interval_secs;

        let archive =
            ImageArchive::process_with_web_cache(&path, self.config.web_cache_to_temp_files)
                .await?;

        let archive = Arc::new(Mutex::new(archive));
        if let Ok(guard) = archive.lock() {
            let filenames = guard.list_images();
            new_self.filenames = Some(filenames);
            new_self.is_web_archive = guard.manifest.meta.web_archive;
            new_self.web_cache_monitor = guard.backend.web_cache_monitor();
        }
        new_self.archive_path = Some(path.clone());
        new_self.total_pages = new_self.filenames.as_ref().map_or(0, |f| f.len());
        new_self.archive = Some(Arc::clone(&archive));
        new_self.thumbnail_mode.thumb_semaphore =
            Arc::new(tokio::sync::Semaphore::new(if new_self.is_web_archive {
                2
            } else {
                8
            }));
        new_self.image_lru = new_image_cache(CACHE_SIZE);
        new_self.current_page = 0;
        new_self.mode = crate::modes::ReaderMode::ImageView;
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
        let read_ahead = if self.is_web_archive {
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

fn page_step(double_page_mode: bool) -> usize {
    if double_page_mode { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::page_step;

    #[test]
    fn page_step_matches_single_and_double_page_modes() {
        assert_eq!(page_step(false), 1);
        assert_eq!(page_step(true), 2);
    }
}
