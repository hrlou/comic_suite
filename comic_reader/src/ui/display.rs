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
        let mut archive_reading = None;
        let mut saved_filenames = None;
        let can_rename = self.can_move_comic();
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(archive_mutex) = self.archive.clone() else {
                ui.centered_and_justified(|ui| ui.label("Open a comic to edit its metadata."));
                return;
            };
            let mut archive = match archive_mutex.try_lock() {
                Ok(archive) => archive,
                Err(std::sync::TryLockError::WouldBlock) => {
                    ui.centered_and_justified(|ui| {
                        ui.spinner();
                        ui.label("Waiting for comic data...");
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return;
                }
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    ui.centered_and_justified(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, "Comic archive lock failed.");
                    });
                    return;
                }
            };

            let mut editor = ManifestEditor::new(
                &mut archive,
                default_reading,
                self.image_view_mode.right_to_left,
                self.config.delete_source_after_conversion,
                &mut self.manifest_editor_state,
            );
            editor.set_can_rename(can_rename);
            match futures::executor::block_on(editor.ui(ui)) {
                Ok(action) => editor_action = action,
                Err(error) => {
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.error(format!("Could not save comic metadata: {error}"), None);
                    }
                }
            }
            if matches!(
                editor_action,
                crate::ui::manifest_editor::ManifestEditorAction::Saved
                    | crate::ui::manifest_editor::ManifestEditorAction::SavedAndExit
            ) {
                let filenames = archive.list_images();
                let spreads = crate::modes::CustomSpreadLayout::from_manifest(
                    &filenames,
                    &archive.manifest.stitches,
                );
                saved_filenames = Some((filenames, spreads));
            }
            archive_reading = archive.manifest.reading;
        });

        match editor_action {
            action @ (crate::ui::manifest_editor::ManifestEditorAction::Saved
            | crate::ui::manifest_editor::ManifestEditorAction::SavedAndExit) => {
                if let Some((filenames, spreads)) = saved_filenames {
                    self.image_view_mode.custom_spreads = spreads;
                    self.current_page = current_filename
                        .as_ref()
                        .and_then(|filename| filenames.iter().position(|name| name == filename))
                        .unwrap_or(self.current_page.min(filenames.len().saturating_sub(1)));
                    self.total_pages = filenames.len();
                    self.filenames = Some(Arc::new(filenames));
                    self.image_lru = new_image_cache(CACHE_SIZE);
                    self.image_view_mode.on_page_changed();
                    if self.image_view_mode.double_page_mode
                        && self.image_view_mode.spread_mode == SpreadMode::Custom
                    {
                        self.current_page = self.image_view_mode.spread_start(self.current_page);
                    }
                    self.thumbnail_mode.clear_cache();
                    crate::modes::thumbnail_mode::clear_grid_texture_cache(ctx);
                }
                if matches!(
                    action,
                    crate::ui::manifest_editor::ManifestEditorAction::SavedAndExit
                ) {
                    self.mode = self
                        .pending_editor_navigation
                        .take()
                        .unwrap_or(crate::modes::ReaderMode::ImageView);
                }
            }
            crate::ui::manifest_editor::ManifestEditorAction::Convert => {
                self.start_cbz_conversion(ctx);
            }
            crate::ui::manifest_editor::ManifestEditorAction::Rename(name) => {
                self.start_comic_rename(&name, ctx);
            }
            crate::ui::manifest_editor::ManifestEditorAction::Exit => {
                self.mode = self
                    .pending_editor_navigation
                    .take()
                    .unwrap_or(crate::modes::ReaderMode::ImageView);
            }
            crate::ui::manifest_editor::ManifestEditorAction::Inspect(first, second) => {
                inspect_page = Some((first, second));
            }
            crate::ui::manifest_editor::ManifestEditorAction::Continue => {}
        }

        if !self.manifest_editor_state.has_open_dialog() {
            self.pending_editor_navigation = None;
        }

        if let Some(reading) = archive_reading {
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

        if let Some((first, second)) = inspect_page {
            self.inspect_editor_source(ctx, &first, second.as_deref());
        }
    }

    fn inspect_editor_source(&mut self, ctx: &egui::Context, source: &str, second: Option<&str>) {
        let filenames = self.filenames.as_deref().map(Vec::as_slice);
        let first = inspection_page_index(filenames, source);
        let pair = match second {
            Some(source) => inspection_page_index(filenames, source).map(Some),
            None => Some(None),
        };
        if let (Some(page), Some(pair)) = (first, pair) {
            self.inspect_editor_page(page, pair);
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
            if ui.available_width() < 600.0 || self.archive_loading() {
                self.display_top_menus(ui);
                self.display_top_controls(ui);
            } else {
                ui.horizontal(|ui| {
                    self.display_top_menus(ui);
                    self.display_top_controls(ui);
                });
            }
        });
    }

    fn display_top_menus(&mut self, ui: &mut Ui) {
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let menu_width: f32 = ["File", "View", "Tools", "Help"]
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap((*label).to_owned(), font_id.clone(), Color32::WHITE)
                    .size()
                    .x
                    + 2.0 * ui.spacing().button_padding.x
                    + ui.spacing().item_spacing.x
            })
            .sum();
        ui.scope(|ui| {
            ui.set_max_width(menu_width);
            egui::MenuBar::new().ui(ui, |ui| {
                toolbar::ui_file(self, ui);
                toolbar::ui_view(self, ui);
                toolbar::ui_tools(self, ui);
                toolbar::ui_help(self, ui);
            });
        });
        if self.archive_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Opening comic...");
            });
        }
    }

    fn display_top_controls(&mut self, ui: &mut Ui) -> (egui::Rect, egui::Rect, egui::Rect) {
        ui.horizontal(|ui| {
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    let settings = ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("\u{f013}")
                                    .family(egui::FontFamily::Name("FontAwesome".into())),
                            )
                            .selected(self.mode == crate::modes::ReaderMode::Settings),
                        )
                        .on_hover_text("Settings");
                    if settings.clicked() {
                        self.toggle_settings();
                    }
                    let reload = ui
                        .add_enabled(
                            !self.config.recent_comics.is_empty() && !self.archive_loading(),
                            egui::Button::new(
                                egui::RichText::new("\u{f1da}")
                                    .family(egui::FontFamily::Name("FontAwesome".into())),
                            ),
                        )
                        .on_hover_text("Reload last comic read");
                    if reload.clicked() {
                        self.new_page = self.config.recent_comics.first().map(PathBuf::from);
                    }
                    let adjustments = toolbar::ui_image_adjustments(self, ui);
                    ui.separator();
                    toolbar::ui_navigation(self, ui);
                    (settings.rect, reload.rect, adjustments.rect)
                },
            )
            .inner
        })
        .inner
    }

    fn display_notification_bar(&mut self, ctx: &Context, bottom_bar_height: f32) {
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
            .anchor(egui::Align2::LEFT_BOTTOM, [2.0, -bottom_bar_height - 4.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                toolbar::ui_log_msg(ui, &msg, kind);
            });
    }

    /// Draw the bottom bar (zoom, navigation, page info).
    pub fn display_bottom_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bottom_bar_height = if self.archive_path.is_some()
            && matches!(
                self.mode,
                crate::modes::ReaderMode::ImageView | crate::modes::ReaderMode::ThumbnailGrid
            ) {
            egui::Panel::bottom("bottom_bar")
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        toolbar::ui_page_nav(self, ui, self.total_pages);
                        ui.separator();
                        toolbar::ui_goto_page(self, ui);
                        if self.mode == crate::modes::ReaderMode::ImageView {
                            ui.separator();
                            toolbar::ui_zoom_slider(self, ui);
                        } else {
                            ui.separator();
                            let zoom_out = self
                                .config
                                .controls
                                .binding(crate::controls::ControlAction::ZoomOut)
                                .label(ui.ctx());
                            let zoom_in = self
                                .config
                                .controls
                                .binding(crate::controls::ControlAction::ZoomIn)
                                .label(ui.ctx());
                            ui.label(format!("Grid zoom: {zoom_out} / {zoom_in}"));
                        }
                    });
                })
                .response
                .rect
                .height()
        } else {
            0.0
        };
        self.display_notification_bar(&ctx, bottom_bar_height);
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
    use std::sync::Arc;

    #[test]
    fn top_controls_are_aligned_to_right_edge() {
        for width in [320.0, 800.0] {
            let ctx = egui::Context::default();
            let mut app = CBZViewerApp::default();
            app.archive_path = Some("comic.cbz".into());
            let mut settings = egui::Rect::NOTHING;
            let mut reload = egui::Rect::NOTHING;
            let mut adjustments = egui::Rect::NOTHING;
            let mut right_edge = 0.0;
            let mut item_spacing = 0.0;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    right_edge = ui.max_rect().right();
                    item_spacing = ui.spacing().item_spacing.x;
                    (settings, reload, adjustments) = app.display_top_controls(ui);
                },
            )
            .drop_without_applying_deltas();
            assert!((right_edge - settings.right()).abs() < 1.0);
            assert!(reload.right() <= settings.left());
            assert!(
                (settings.left() - reload.right() - item_spacing).abs() < 1.0,
                "reload should be immediately left of settings"
            );
            assert!(
                (reload.left() - adjustments.right() - item_spacing).abs() < 1.0,
                "adjustments should be immediately left of reload"
            );
            assert!((adjustments.center().y - settings.center().y).abs() < 1.0);
            assert!(
                settings.top() < 100.0,
                "controls are vertically misplaced: {settings:?}"
            );
        }
    }

    #[test]
    fn reload_button_opens_most_recent_comic() {
        let ctx = egui::Context::default();
        crate::ui::fonts::setup_fonts(&ctx, None).unwrap();
        let mut app = CBZViewerApp::default();
        let reload_rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let frame = |app: &mut CBZViewerApp, events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 100.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    reload_rect.set(app.display_top_controls(ui).1);
                    ui.ctx().fonts_mut(|fonts| {
                        let font =
                            egui::FontId::new(14.0, egui::FontFamily::Name("FontAwesome".into()));
                        assert!(fonts.has_glyph(&font, '\u{f1da}'));
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        let click_events = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        frame(&mut app, Vec::new());
        let pos = reload_rect.get().center();
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert!(app.new_page.is_none());

        app.config.recent_comics = vec!["latest.cbz".into(), "older.cbz".into()];
        frame(&mut app, Vec::new());
        let pos = reload_rect.get().center();
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(
            app.new_page.as_deref(),
            Some(std::path::Path::new("latest.cbz"))
        );
    }

    #[tokio::test]
    async fn editor_frame_does_not_wait_for_busy_archive() {
        let directory = tempfile::tempdir().unwrap();
        let archive = std::sync::Arc::new(std::sync::Mutex::new(
            crate::prelude::ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let guard = archive.lock().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.archive = Some(archive.clone());
        let thread = std::thread::spawn(move || {
            let ctx = egui::Context::default();
            ctx.run_ui(egui::RawInput::default(), |ui| {
                app.display_manifest_editor(ui);
            })
            .drop_without_applying_deltas();
            sender.send(()).unwrap();
        });
        let result = receiver.recv_timeout(std::time::Duration::from_secs(2));
        drop(guard);
        thread.join().unwrap();
        assert!(result.is_ok(), "editor waited for a busy archive");
    }

    #[tokio::test]
    async fn editor_renders_while_reader_pages_are_still_loading() {
        let directory = tempfile::tempdir().unwrap();
        let archive = crate::prelude::ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.archive = Some(std::sync::Arc::new(std::sync::Mutex::new(archive)));
        app.loading_pages.lock().unwrap().insert(0);
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            app.display_manifest_editor(ui);
        })
        .drop_without_applying_deltas();
        assert!(app.manifest_editor_state.has_draft());
    }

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
        app.filenames = Some(Arc::new(vec!["saved.png".to_owned()]));
        app.inspect_editor_source(&egui::Context::default(), "new.png", None);

        assert_eq!(app.mode, ReaderMode::ComicEditor);
        let logger = app.ui_logger.lock().unwrap();
        assert!(matches!(
            &logger.message,
            Some((message, UiLogLevel::Warning))
                if message == "Save Changes before inspecting this page."
        ));
        assert_eq!(logger.timeout_override, None);
    }

    #[test]
    fn inspection_resolves_both_stitched_sources_and_rejects_unsaved_partner() {
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ComicEditor;
        app.filenames = Some(Arc::new(vec![
            "first.png".into(),
            "second.png".into(),
            "third.png".into(),
        ]));
        app.total_pages = 3;
        let ctx = egui::Context::default();
        app.inspect_editor_source(&ctx, "third.png", Some("first.png"));
        assert_eq!(app.mode, ReaderMode::ImageView);
        assert_eq!(app.current_page, 2);
        assert_eq!(app.image_view_mode.paired_page(2, 3), Some(0));
        app.mode = ReaderMode::ComicEditor;
        app.inspect_editor_source(&ctx, "first.png", Some("new.png"));
        assert_eq!(app.mode, ReaderMode::ComicEditor);
        assert!(matches!(
            &app.ui_logger.lock().unwrap().message,
            Some((message, UiLogLevel::Warning))
                if message == "Save Changes before inspecting this page."
        ));
    }
}
