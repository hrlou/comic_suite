//! Main reader panels, status bars, and auxiliary windows.

use crate::prelude::*;
use crate::ui::toolbar;

impl CBZViewerApp {
    pub fn display_main_empty(&mut self, ctx: &egui::Context) {
        self.mode = crate::modes::ReaderMode::Home;
        self.show_reader_mode(ctx);
    }

    pub fn display_manifest_editor(&mut self, ctx: &egui::Context) {
        let default_reading = ReadingSettings {
            dual_page_mode: self.image_view_mode.double_page_mode,
            spread_alignment: self.image_view_mode.spread_alignment,
            right_to_left: self.image_view_mode.right_to_left,
        };
        let mut updated_reading = None;
        if let Some(archive_mutex) = &self.archive {
            if let Ok(mut archive) = archive_mutex.try_lock() {
                if !self.loading_pages.lock().unwrap().is_empty() && self.total_pages > 0 {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.warn(
                            "Please wait for all images to finish loading before editing the manifest.",
                            None,
                        );
                    }
                } else {
                    let mut editor = ManifestEditor::new(&mut archive, default_reading);
                    // Extract the mutable reference before the closure to avoid borrow checker issues
                    let show_manifest_editor = &mut self.show_manifest_editor;

                    // Clone the logger Arc<Mutex<...>> before the closure
                    let logger = self.ui_logger.clone();

                    // Run the editor UI, ensuring no borrow of self inside the closure
                    let window_output = {
                        let editor_ref = &mut editor;
                        Window::new("Edit Manifest")
                            .open(show_manifest_editor)
                            .show(ctx, |ui| {
                                futures::executor::block_on(editor_ref.ui(ui, ctx))
                            })
                    };

                    if let Some(window_output) = window_output {
                        if let Some(Err(_)) = window_output.inner {
                            if let Ok(mut logger) = logger.lock() {
                                logger.error("Cannot edit Manifest", None);
                            }
                        }
                    }

                    updated_reading = archive.manifest.reading;
                }
            }
        }

        if let Some(reading) = updated_reading {
            let layout_changed = self.image_view_mode.double_page_mode != reading.dual_page_mode
                || self.image_view_mode.spread_alignment != reading.spread_alignment;
            self.image_view_mode.double_page_mode = reading.dual_page_mode;
            self.image_view_mode.spread_alignment = reading.spread_alignment;
            self.image_view_mode.right_to_left = reading.right_to_left;

            if layout_changed {
                if reading.dual_page_mode {
                    self.current_page = reading.spread_alignment.spread_start(self.current_page);
                }
                self.image_view_mode.on_page_changed();
            }
        }
    }

    /// Draw the top bar (navigation, mode toggles, file info).
    pub fn display_top_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                egui::menu::bar(ui, |ui| {
                    toolbar::ui_file(self, ui);
                    toolbar::ui_view(self, ui);
                    toolbar::ui_tools(self, ui);
                    toolbar::ui_help(self, ui);
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    toolbar::ui_navigation(self, ui);
                });
            });
        });
    }

    pub fn display_notification_bar(&mut self, ctx: &Context) {
        let ref ui_logger = self.ui_logger.lock();
        let (msg, kind) = if let Ok(logger) = ui_logger {
            if let Some((msg, kind)) = &logger.message {
                (msg.clone(), kind.clone())
            } else {
                return; // No message to display
            }
        } else {
            return; // Failed to lock logger
        };
        egui::Area::new("notification_area".into())
            .anchor(egui::Align2::LEFT_BOTTOM, [2.0, -24.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                toolbar::ui_log_msg(ui, &msg, kind);
            });
    }

    /// Draw the bottom bar (zoom, navigation, page info).
    pub fn display_bottom_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.archive_path.is_some()
                    && self.mode != crate::modes::ReaderMode::FolderBrowser
                {
                    toolbar::ui_zoom_slider(self, ui);
                    ui.separator();
                    toolbar::ui_goto_page(self, ui);
                    ui.separator();
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        toolbar::ui_page_nav(self, ui, self.total_pages);
                    });
                }
            });
        });
        self.display_notification_bar(ctx);
    }
}
