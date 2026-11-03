//! Dispatches user actions from the UI to reader and archive operations.

use super::export::export_comic_as_cbz;
use super::{CBZViewerApp, ComicExportProgress};
use crate::prelude::*;

impl CBZViewerApp {
    pub(super) fn on_changes(&mut self, ctx: &Context) {
        // Handle goto page logic
        if self.on_goto_page {
            self.on_goto_page = false;
            // Parse the page number from the goto box
            if let Ok(page) = self.page_goto_box.trim().parse::<usize>() {
                let page = page.saturating_sub(1); // Convert to 0-based index
                if self.goto_page(page) {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.info(format!("Navigated to page {}", page + 1), None);
                    }
                } else {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.warn(format!("Failed to navigate to page {}", page + 1), None);
                    }
                }
            } else {
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.warn("Invalid page number entered".to_string(), None);
                }
            }
        }

        if self.on_new_comic {
            self.on_new_comic = false;
            if let Some(path) = crate::comic_filters!().set_file_name("Comic").save_file() {
                if let Err(error) = ZipImageArchive::create_from_path(&path) {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.error(format!("Failed to create comic: {error}"), None);
                    }
                    return;
                }
                self.show_manifest_editor = true;
                self.new_page = Some(path);
                return; // Prevent further update with old state
            }
        }
        if self.on_open_comic {
            self.on_open_comic = false;
            if let Some(path) = crate::comic_filters!().set_file_name("Comic").pick_file() {
                // let _ = self.load_new_file(path);
                self.new_page = Some(path);
                return; // Prevent further update with old state
            }
        }
        if self.on_open_folder {
            self.on_open_folder = false;
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                // let _ = self.load_new_file(path);
                self.new_page = Some(path);
                return;
            }
        }
        // Handle the async image saving outside the closure
        if self.on_save_image {
            self.on_save_image = false;
            let ui_logger = self.ui_logger.clone();
            let archive = self.archive.clone();
            let filenames = self.filenames.clone();
            let current_page = self.current_page;
            // Spawn a background task to avoid blocking the UI
            tokio::spawn(async move {
                if let Some(archive_mutex) = archive {
                    // Lock and extract the filename while holding the lock
                    let filename = filenames
                        .as_ref()
                        .and_then(|f| f.get(current_page).cloned())
                        .unwrap_or_else(|| "image".to_string());

                    // Clone the Arc<Mutex<ImageArchive>> for use in async block
                    let archive_clone = archive_mutex.clone();

                    // Clone the filename for use after the lock is dropped
                    let filename_clone = filename.clone();

                    // Lock the archive, extract what is needed, and drop the guard before await
                    let image_data = {
                        let mut archive_guard = archive_clone.lock().unwrap();
                        // Clone the data needed for the async call
                        let filename_owned = filename_clone.clone();
                        // Call the async function and await it while holding the lock
                        // If possible, refactor read_image_by_name to not borrow self
                        futures::executor::block_on(
                            archive_guard.read_image_by_name(&filename_owned),
                        )
                    };

                    if let Ok(image) = image_data {
                        let image_vec: Vec<u8> = image.into();

                        use std::path::Path;
                        let basename = Path::new(&filename)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&filename);
                        log::info!("Saving image as {}", basename);

                        if let Some(save_path) = rfd::FileDialog::new()
                            .set_title("Save Image")
                            .set_file_name(basename)
                            .save_file()
                        {
                            use tokio::io::AsyncWriteExt;
                            match tokio::fs::File::create(&save_path).await {
                                Ok(mut file) => {
                                    if let Err(e) = file.write_all(&image_vec).await {
                                        if let Ok(mut logger) = ui_logger.lock() {
                                            logger.error(
                                                format!("Failed to save image: {}", e),
                                                None,
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    if let Ok(mut logger) = ui_logger.lock() {
                                        logger.error(format!("Failed to save image: {}", e), None);
                                    }
                                }
                            }
                        } else {
                            if let Ok(mut logger) = ui_logger.lock() {
                                logger.warn("No file selected for saving".to_string(), None);
                            }
                        }
                    } else {
                        if let Ok(mut logger) = ui_logger.lock() {
                            logger.warn("No image to save".to_string(), None);
                        }
                    }
                }
            });
        }
        if self.on_save_comic {
            self.on_save_comic = false;
            let (Some(archive), Some(filenames), Some(archive_path)) = (
                self.archive.clone(),
                self.filenames.clone(),
                self.archive_path.clone(),
            ) else {
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.warn("No comic is loaded to save", None);
                }
                return;
            };

            let stem = archive_path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Comic");
            let suffix = if self.is_web_archive { "local" } else { "copy" };
            let output_name = format!("{stem} {suffix}.cbz");
            if let Some(output_path) = rfd::FileDialog::new()
                .set_title("Save Comic as CBZ")
                .add_filter("Comic CBZ", &["cbz"])
                .set_file_name(&output_name)
                .save_file()
            {
                let ui_logger = self.ui_logger.clone();
                let ctx = ctx.clone();
                let progress = Arc::new(Mutex::new(ComicExportProgress {
                    completed_pages: 0,
                    total_pages: filenames.len(),
                    current_page: None,
                    network_bytes: 0,
                    is_web_archive: self.is_web_archive,
                    result: None,
                }));
                self.comic_export_progress = Some(Arc::clone(&progress));
                let is_web_archive = self.is_web_archive;
                tokio::task::spawn_blocking(move || {
                    let result = export_comic_as_cbz(
                        &archive,
                        &filenames,
                        &output_path,
                        &progress,
                        is_web_archive,
                        &ctx,
                    );

                    if let Ok(mut progress) = progress.lock() {
                        progress.current_page = None;
                        progress.result = Some(result.clone());
                    }
                    ctx.request_repaint();

                    match result {
                        Ok(()) => {
                            if let Ok(mut logger) = ui_logger.lock() {
                                logger.info(
                                    format!("Saved comic as {}", output_path.display()),
                                    None,
                                );
                            }
                        }
                        Err(error) => {
                            if let Ok(mut logger) = ui_logger.lock() {
                                logger.error(format!("Failed to save comic: {error}"), None);
                            }
                        }
                    }
                });
            }
        }
    }
}
