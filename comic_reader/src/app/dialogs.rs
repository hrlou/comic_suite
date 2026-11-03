//! Handles file selection and settings dialogs.

use super::CBZViewerApp;
use super::export::format_bytes;
use crate::prelude::*;

impl CBZViewerApp {
    pub(super) fn show_comic_export_progress(&mut self, ctx: &Context) {
        let Some(progress_state) = self.comic_export_progress.as_ref().cloned() else {
            return;
        };
        let Ok(progress) = progress_state.lock() else {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.error("Comic export progress state was poisoned", None);
            }
            self.comic_export_progress = None;
            return;
        };

        let completed_pages = progress.completed_pages;
        let total_pages = progress.total_pages;
        let current_page = progress.current_page;
        let network_bytes = progress.network_bytes;
        let is_web_archive = progress.is_web_archive;
        let result = progress.result.clone();
        drop(progress);

        let mut open = true;
        let mut close_requested = false;
        let draw_contents = |ui: &mut Ui| {
            let fraction = if total_pages == 0 {
                0.0
            } else {
                completed_pages as f32 / total_pages as f32
            };
            ui.add(
                egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                    .show_percentage()
                    .text(format!("{completed_pages} / {total_pages} pages")),
            );
            if let Some(page) = current_page {
                ui.label(format!("Downloading page {page} of {total_pages}..."));
            }
            if is_web_archive {
                ui.label(format!("Network usage: {}", format_bytes(network_bytes)));
            }
            match &result {
                Some(Ok(())) => {
                    ui.label("Export complete");
                    if ui.button("Close").clicked() {
                        close_requested = true;
                    }
                }
                Some(Err(error)) => {
                    ui.label(format!("Export failed: {error}"));
                    if ui.button("Close").clicked() {
                        close_requested = true;
                    }
                }
                None => {
                    ui.label("Exporting comic...");
                }
            }
        };
        let window = egui::Window::new("Export Comic")
            .collapsible(false)
            .resizable(false);
        if result.is_some() {
            window.open(&mut open).show(ctx, draw_contents);
        } else {
            window.show(ctx, draw_contents);
        }
        if result.is_some() && (!open || close_requested) {
            self.comic_export_progress = None;
        }
    }

    pub(super) fn show_settings(&mut self, ctx: &Context) {
        egui::Window::new("Settings")
            .open(&mut self.show_settings)
            .show(ctx, |ui| {
                ui.label("Web comic image cache");
                let previous = self.config.web_cache_to_temp_files;
                let response = ui.checkbox(
                    &mut self.config.web_cache_to_temp_files,
                    "Store downloaded images in temporary files",
                );
                response.on_hover_text(
                    "Keeps downloaded web comic pages off the image cache in RAM. Applies to web comics opened after changing this setting.",
                );
                ui.label("Downloaded pages stay cached until their comic is closed.");
                if self.config.web_cache_to_temp_files != previous {
                    if let Err(error) = self.config.save() {
                        self.config.web_cache_to_temp_files = previous;
                        if let Ok(mut logger) = self.ui_logger.lock() {
                            logger.error(format!("Failed to save settings: {error}"), None);
                        }
                    }
                }
            });
    }
}
