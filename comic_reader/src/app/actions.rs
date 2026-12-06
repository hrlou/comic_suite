//! Dispatches user actions from the UI to reader and archive operations.

use super::export::{SpreadExportSettings, export_comic_as_cbz, prepare_page_export};
use super::{CBZViewerApp, ComicExportJob, ComicExportProgress, ConversionCompletion};
use crate::prelude::*;

#[cfg(test)]
mod tests;

impl CBZViewerApp {
    pub(crate) fn start_cbz_conversion(&mut self, ctx: &Context) {
        if self.comic_export_progress.is_some() || !self.comic_export_queue.is_empty() {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("Close the export queue before converting a comic", None);
            }
            return;
        }
        let (Some(archive), Some(source_path), Some(filenames)) = (
            self.archive.clone(),
            self.archive_path.clone(),
            self.filenames.clone(),
        ) else {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.error("No archive is loaded to convert", None);
            }
            return;
        };
        let output_path = default_cbz_output_path(&source_path);
        let delete_source = self.config.delete_source_after_conversion;
        let progress = Arc::new(Mutex::new(ComicExportProgress {
            output_path: output_path.clone(),
            completed_pages: 0,
            total_pages: filenames.len(),
            current_page: None,
            network_bytes: 0,
            has_remote_pages: false,
            result: None,
            conversion: Some(ConversionCompletion {
                source_path,
                output_path: output_path.clone(),
                delete_source,
            }),
            conversion_followup_processed: false,
        }));
        self.comic_export_progress = Some(Arc::clone(&progress));
        let ctx = ctx.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let result = match archive.lock() {
                Ok(mut archive) => runtime
                    .block_on(convert_to_cbz_with_progress(
                        &mut archive,
                        &output_path,
                        |completed, total| {
                            if let Ok(mut progress) = progress.lock() {
                                progress.completed_pages = completed;
                                progress.total_pages = total;
                                progress.current_page =
                                    (completed < total).then_some(completed + 1);
                            }
                            ctx.request_repaint();
                        },
                    ))
                    .map_err(|error| error.to_string()),
                Err(_) => Err("Comic archive lock was poisoned".to_owned()),
            };
            if let Ok(mut progress) = progress.lock() {
                progress.current_page = None;
                progress.result = Some(result);
            }
            ctx.request_repaint();
        });
    }

    fn enqueue_comic_export(&mut self, job: ComicExportJob, ctx: &Context) {
        let destination_in_use = self
            .comic_export_queue
            .iter()
            .any(|queued| queued.output_path == job.output_path)
            || self.comic_export_progress.as_ref().is_some_and(|progress| {
                progress
                    .lock()
                    .map_or(true, |progress| progress.output_path == job.output_path)
            });
        if destination_in_use {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn(
                    format!(
                        "An export to {} is already in the queue",
                        job.output_path.display()
                    ),
                    None,
                );
            }
            return;
        }
        self.comic_export_queue.push_back(job);
        if self.comic_export_progress.is_none() {
            self.start_next_comic_export(ctx);
        }
    }

    pub(super) fn start_next_comic_export(&mut self, ctx: &Context) {
        let Some(job) = self.comic_export_queue.pop_front() else {
            return;
        };
        let progress = Arc::new(Mutex::new(ComicExportProgress {
            output_path: job.output_path.clone(),
            completed_pages: 0,
            total_pages: job.filenames.len(),
            current_page: None,
            network_bytes: 0,
            has_remote_pages: job.has_remote_pages,
            result: None,
            conversion: None,
            conversion_followup_processed: false,
        }));
        self.comic_export_progress = Some(Arc::clone(&progress));
        let ui_logger = self.ui_logger.clone();
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || {
            let result = export_comic_as_cbz(
                &job.archive,
                &job.filenames,
                &job.spread_settings,
                &job.output_path,
                &progress,
                job.has_remote_pages,
                &ctx,
            );
            if let Ok(mut progress) = progress.lock() {
                progress.current_page = None;
                progress.result = Some(result.clone());
            }
            ctx.request_repaint();
            if let Ok(mut logger) = ui_logger.lock() {
                match result {
                    Ok(()) => logger.info(
                        format!("Saved comic as {}", job.output_path.display()),
                        None,
                    ),
                    Err(error) => logger.error(format!("Failed to save comic: {error}"), None),
                }
            }
        });
    }

    pub(super) fn on_changes(&mut self, ctx: &Context) {
        self.on_changes_with_move_dialog(ctx, || {
            rfd::FileDialog::new()
                .set_title("Move Comic to Folder")
                .pick_folder()
        });
    }

    fn on_changes_with_move_dialog(
        &mut self,
        ctx: &Context,
        choose_move_directory: impl FnOnce() -> Option<PathBuf>,
    ) {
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
                self.open_editor_on_load = true;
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
        if self.on_move_comic {
            self.on_move_comic = false;
            if self.can_move_comic()
                && let Some(directory) = choose_move_directory()
            {
                self.start_comic_move(directory, ctx);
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
            let total_pages = self.total_pages;
            let paired_page = self.image_view_mode.paired_page(current_page, total_pages);
            let force_pair = self.image_view_mode.spread_mode == SpreadMode::Custom
                || self
                    .image_view_mode
                    .inspection_pair
                    .is_some_and(|(first, _)| first == current_page);
            let first_on_left = !self.image_view_mode.right_to_left;
            let adjustments = self.config.image_adjustments;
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
                        let Ok(mut archive_guard) = archive_clone.lock() else {
                            if let Ok(mut logger) = ui_logger.lock() {
                                logger.error(
                                    "Comic archive lock was poisoned while saving the page.",
                                    None,
                                );
                            }
                            return;
                        };
                        let filename_owned = filename_clone.clone();
                        futures::executor::block_on(
                            archive_guard.read_image_by_name(&filename_owned),
                        )
                    };

                    if let Ok(image) = image_data {
                        let image_vec: Vec<u8> = image.into();
                        let mut second_image = None;

                        if let Some(second_page) = paired_page {
                            if let Some(second_filename) =
                                filenames.as_ref().and_then(|pages| pages.get(second_page))
                            {
                                let second_data = {
                                    let Ok(mut archive_guard) = archive_clone.lock() else {
                                        if let Ok(mut logger) = ui_logger.lock() {
                                            logger.error(
                                                "Comic archive lock was poisoned while saving the spread.",
                                                None,
                                            );
                                        }
                                        return;
                                    };
                                    futures::executor::block_on(
                                        archive_guard.read_image_by_name(second_filename),
                                    )
                                };
                                let second_data = match second_data {
                                    Ok(image) => Vec::<u8>::from(image),
                                    Err(error) => {
                                        if let Ok(mut logger) = ui_logger.lock() {
                                            logger.error(
                                                format!("Failed to read stitched page: {error}"),
                                                None,
                                            );
                                        }
                                        return;
                                    }
                                };

                                second_image = Some(second_data);
                            }
                        }

                        let (save_name, image_vec) = match prepare_page_export(
                            &filename,
                            image_vec,
                            second_image.as_deref(),
                            force_pair,
                            first_on_left,
                            adjustments,
                        ) {
                            Ok(output) => output,
                            Err(error) => {
                                if let Ok(mut logger) = ui_logger.lock() {
                                    logger.error(format!("Failed to prepare image: {error}"), None);
                                }
                                return;
                            }
                        };

                        if let Some(save_path) = rfd::FileDialog::new()
                            .set_title("Save Image")
                            .set_file_name(&save_name)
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
            let suffix = if self.has_remote_pages {
                "local"
            } else {
                "copy"
            };
            let output_name = format!("{stem} {suffix}.cbz");
            if let Some(output_path) = rfd::FileDialog::new()
                .set_title("Save Comic as CBZ")
                .add_filter("Comic CBZ", &["cbz"])
                .set_file_name(&output_name)
                .save_file()
            {
                let spread_settings = SpreadExportSettings {
                    dual_page_mode: self.image_view_mode.double_page_mode,
                    spread_mode: self.image_view_mode.spread_mode,
                    right_to_left: self.image_view_mode.right_to_left,
                    aligned_spreads: self.image_view_mode.aligned_spreads.clone(),
                    custom_spreads: self.image_view_mode.custom_spreads.clone(),
                };
                self.enqueue_comic_export(
                    ComicExportJob {
                        archive,
                        filenames,
                        spread_settings,
                        output_path,
                        has_remote_pages: self.has_remote_pages,
                    },
                    ctx,
                );
            }
        }
    }
}
