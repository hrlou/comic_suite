//! Main reader panels, status bars, and auxiliary windows.

use crate::prelude::*;
use crate::ui::toolbar;

impl CBZViewerApp {
    pub fn display_main_empty(&mut self, ui: &mut egui::Ui) {
        self.mode = crate::modes::ReaderMode::Home;
        self.show_reader_mode(ui);
    }

    pub fn display_manifest_editor(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        let default_reading = ReadingSettings {
            dual_page_mode: false,
            spread_mode: SpreadMode::Aligned,
            spread_alignment: self.image_view_mode.spread_alignment,
            right_to_left: None,
        };
        let current_filename = self
            .filenames
            .as_ref()
            .and_then(|filenames| filenames.get(self.current_page))
            .cloned();
        let mut editor_action = crate::ui::manifest_editor::ManifestEditorAction::Continue;
        let mut inspect_page = None;
        egui::CentralPanel::default().show(ui, |ui| {
            if !self.loading_pages.lock().unwrap().is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label("Waiting for current page loads to finish before editing.");
                });
                return;
            }
            let Some(archive_mutex) = self.archive.clone() else {
                ui.centered_and_justified(|ui| ui.label("Open a comic to edit its metadata."));
                return;
            };
            let preview_archive = archive_mutex.clone();
            let Ok(mut archive) = archive_mutex.try_lock() else {
                ui.centered_and_justified(|ui| ui.label("Comic is busy. Please try again."));
                return;
            };

            let mut editor = ManifestEditor::new(
                &mut archive,
                preview_archive,
                default_reading,
                self.image_view_mode.right_to_left,
                self.config.delete_source_after_conversion,
                &mut self.manifest_editor_state,
            );
            match futures::executor::block_on(editor.ui(ui)) {
                Ok(action) => editor_action = action,
                Err(error) => {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.error(format!("Could not save comic metadata: {error}"), None);
                    }
                }
            }
        });

        match editor_action {
            action @ (crate::ui::manifest_editor::ManifestEditorAction::Saved
            | crate::ui::manifest_editor::ManifestEditorAction::SavedAndExit) => {
                if let Some(archive) = &self.archive
                    && let Ok(archive) = archive.lock()
                {
                    let filenames = archive.list_images();
                    self.image_view_mode.custom_spreads =
                        crate::modes::CustomSpreadLayout::from_manifest(
                            &filenames,
                            &archive.manifest.stitches,
                        );
                    self.current_page = current_filename
                        .as_ref()
                        .and_then(|filename| filenames.iter().position(|name| name == filename))
                        .unwrap_or(self.current_page.min(filenames.len().saturating_sub(1)));
                    self.total_pages = filenames.len();
                    self.filenames = Some(filenames);
                    self.image_lru = new_image_cache(CACHE_SIZE);
                    self.image_view_mode.on_page_changed();
                    if self.image_view_mode.double_page_mode
                        && self.image_view_mode.spread_mode == SpreadMode::Custom
                    {
                        self.current_page = self.image_view_mode.spread_start(self.current_page);
                    }
                    self.thumbnail_mode.thumbnail_cache.lock().unwrap().clear();
                    crate::modes::thumbnail_mode::clear_grid_texture_cache(ctx);
                }
                if matches!(
                    action,
                    crate::ui::manifest_editor::ManifestEditorAction::SavedAndExit
                ) {
                    self.mode = crate::modes::ReaderMode::ImageView;
                }
            }
            crate::ui::manifest_editor::ManifestEditorAction::Convert => {
                self.start_cbz_conversion(ctx);
            }
            crate::ui::manifest_editor::ManifestEditorAction::Exit => {
                self.mode = crate::modes::ReaderMode::ImageView;
            }
            crate::ui::manifest_editor::ManifestEditorAction::Inspect(source) => {
                inspect_page = Some(source);
            }
            crate::ui::manifest_editor::ManifestEditorAction::Continue => {}
        }

        if let Some(reading) = self.archive.as_ref().and_then(|archive| {
            archive
                .lock()
                .ok()
                .and_then(|archive| archive.manifest.reading)
        }) {
            let layout_changed = self.image_view_mode.double_page_mode != reading.dual_page_mode
                || self.image_view_mode.spread_mode != reading.spread_mode
                || self.image_view_mode.spread_alignment != reading.spread_alignment;
            self.image_view_mode.double_page_mode = reading.dual_page_mode;
            self.image_view_mode.spread_mode = reading.spread_mode;
            self.image_view_mode.spread_alignment = reading.spread_alignment;
            if let Some(filenames) = &self.filenames {
                self.image_view_mode.aligned_spreads =
                    crate::modes::CustomSpreadLayout::from_alignment(
                        filenames,
                        reading.spread_alignment,
                    );
            }
            self.image_view_mode.right_to_left =
                reading.right_to_left.unwrap_or(self.config.right_to_left);

            if layout_changed {
                if reading.dual_page_mode {
                    self.current_page = self.image_view_mode.spread_start(self.current_page);
                }
                self.image_view_mode.on_page_changed();
            }
        }

        if let Some(source) = inspect_page {
            self.inspect_editor_source(ctx, &source);
        }
    }

    fn inspect_editor_source(&mut self, ctx: &egui::Context, source: &str) {
        if let Some(page) = inspection_page_index(self.filenames.as_deref(), source) {
            self.inspect_editor_page(page);
        } else {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("Save Changes before inspecting this page.", None);
            }
            ctx.request_repaint();
        }
    }

    /// Draw the top bar (navigation, mode toggles, file info).
    pub fn display_top_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    toolbar::ui_file(self, ui);
                    toolbar::ui_view(self, ui);
                    toolbar::ui_tools(self, ui);
                    toolbar::ui_help(self, ui);
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("\u{f013}")
                                    .family(egui::FontFamily::Name("FontAwesome".into())),
                            )
                            .selected(self.mode == crate::modes::ReaderMode::Settings),
                        )
                        .on_hover_text("Settings")
                        .clicked()
                    {
                        self.toggle_settings();
                    }
                    ui.separator();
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
        egui::Area::new(egui::Id::unique("notification_area"))
            .anchor(egui::Align2::LEFT_BOTTOM, [2.0, -24.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                toolbar::ui_log_msg(ui, &msg, kind);
            });
    }

    /// Draw the bottom bar (zoom, navigation, page info).
    pub fn display_bottom_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::bottom("bottom_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.archive_path.is_some()
                    && matches!(
                        self.mode,
                        crate::modes::ReaderMode::ImageView
                            | crate::modes::ReaderMode::ThumbnailGrid
                    )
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
        self.display_notification_bar(&ctx);
    }
}

fn inspection_page_index(filenames: Option<&[String]>, source: &str) -> Option<usize> {
    filenames?.iter().position(|filename| filename == source)
}

#[cfg(test)]
mod tests {
    use super::{CBZViewerApp, inspection_page_index};
    use crate::modes::ReaderMode;
    use crate::ui::log::UiLogLevel;

    #[test]
    fn inspection_resolves_saved_source_even_when_draft_order_changes() {
        let filenames = vec!["first.png".to_owned(), "second.png".to_owned()];
        assert_eq!(
            inspection_page_index(Some(&filenames), "second.png"),
            Some(1)
        );
        assert_eq!(inspection_page_index(Some(&filenames), "new.png"), None);
        assert_eq!(inspection_page_index(None, "first.png"), None);
    }

    #[test]
    fn inspection_of_unsaved_page_shows_standard_warning() {
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.filenames = Some(vec!["saved.png".to_owned()]);
        app.inspect_editor_source(&egui::Context::default(), "new.png");

        assert_eq!(app.mode, ReaderMode::ComicEditor);
        let logger = app.ui_logger.lock().unwrap();
        assert!(matches!(
            &logger.message,
            Some((message, UiLogLevel::Warning))
                if message == "Save Changes before inspecting this page."
        ));
        assert_eq!(logger.timeout_override, None);
    }
}
