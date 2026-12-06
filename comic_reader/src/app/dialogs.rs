//! Handles file selection and settings dialogs.

use super::CBZViewerApp;
use super::export::format_bytes;
use crate::prelude::*;

#[derive(Clone, Copy)]
pub(super) enum PendingSettingsAction {
    ClearCache,
    ClearHistory,
    ResetSettings,
}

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
        let has_remote_pages = progress.has_remote_pages;
        let result = progress.result.clone();
        let conversion = progress.conversion.clone();
        let followup_processed = progress.conversion_followup_processed;
        let output_path = progress.output_path.clone();
        drop(progress);

        if result.as_ref().is_some_and(Result::is_ok)
            && let Some(conversion) = conversion.as_ref()
            && !followup_processed
        {
            if let Ok(mut progress) = progress_state.lock() {
                progress.conversion_followup_processed = true;
            }
            let previous_config = self.config.clone();
            self.config
                .replace_comic_path(&conversion.source_path, &conversion.output_path);
            match self.config.save() {
                Ok(()) => {
                    if conversion.delete_source
                        && let Err(error) = std::fs::remove_file(&conversion.source_path)
                        && let Ok(mut logger) = self.ui_logger.lock()
                    {
                        logger.warn(
                            format!(
                                "CBZ was created, but the original archive could not be deleted: {error}"
                            ),
                            None,
                        );
                    }
                    self.new_page = Some(conversion.output_path.clone());
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.info(
                            format!("Converted comic to {}", conversion.output_path.display()),
                            None,
                        );
                    }
                }
                Err(error) => {
                    self.config = previous_config;
                    self.new_page = Some(conversion.output_path.clone());
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.error(
                            format!(
                                "CBZ was created, but recent/bookmark paths could not be updated: {error}"
                            ),
                            None,
                        );
                    }
                }
            }
        }

        if let Some(result) = result.as_ref()
            && !self.comic_export_queue.is_empty()
        {
            self.comic_export_results
                .push((output_path, result.clone()));
            self.comic_export_progress = None;
            self.start_next_comic_export(ctx);
            ctx.request_repaint();
            return;
        }

        let mut open = true;
        let mut close_requested = false;
        let is_conversion = conversion.is_some();
        let draw_contents = |ui: &mut Ui| {
            ui.label(format!("Current: {}", output_path.display()));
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
                ui.label(format!(
                    "{} page {page} of {total_pages}...",
                    if is_conversion {
                        "Converting"
                    } else {
                        "Downloading"
                    }
                ));
            }
            if has_remote_pages {
                ui.label(format!("Network usage: {}", format_bytes(network_bytes)));
            }
            if !self.comic_export_queue.is_empty() || !self.comic_export_results.is_empty() {
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        if !self.comic_export_queue.is_empty() {
                            ui.label("Queued:");
                            for job in &self.comic_export_queue {
                                ui.label(job.output_path.display().to_string());
                            }
                        }
                        for (path, result) in &self.comic_export_results {
                            match result {
                                Ok(()) => {
                                    ui.label(format!("Completed: {}", path.display()));
                                }
                                Err(error) => {
                                    ui.label(format!("Failed: {}: {error}", path.display()));
                                }
                            }
                        }
                    });
            }
            match &result {
                Some(Ok(())) => {
                    ui.label(if is_conversion {
                        "Conversion complete"
                    } else {
                        "Export complete"
                    });
                    if ui.button("Close").clicked() {
                        close_requested = true;
                    }
                }
                Some(Err(error)) => {
                    ui.label(format!(
                        "{} failed: {error}",
                        if is_conversion {
                            "Conversion"
                        } else {
                            "Export"
                        }
                    ));
                    if ui.button("Close").clicked() {
                        close_requested = true;
                    }
                }
                None => {
                    ui.label("Exporting comic...");
                }
            }
        };
        let window = egui::Window::new(if is_conversion {
            "Convert to CBZ"
        } else {
            "Export Comic"
        })
        .collapsible(true)
        .resizable(false);
        if result.is_some() {
            window.open(&mut open).show(ctx, draw_contents);
        } else {
            window.show(ctx, draw_contents);
        }
        if result.is_some() && (!open || close_requested) {
            self.comic_export_progress = None;
            self.comic_export_results.clear();
        }
    }

    pub(super) fn show_settings(&mut self, root_ui: &mut Ui) {
        let ctx = root_ui.ctx().clone();
        let ctx = &ctx;
        let previous = self.config.clone();
        let mut close = false;
        let mut history_cleared = false;
        let mut pending_action = self.pending_settings_action;
        egui::CentralPanel::default().show(root_ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Settings");
                ui.separator();
                egui::CollapsingHeader::new("Appearance")
                    .default_open(true)
                    .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut self.config.appearance,
                        crate::config::Appearance::System,
                        "System",
                    );
                    ui.selectable_value(
                        &mut self.config.appearance,
                        crate::config::Appearance::Light,
                        "Light",
                    );
                    ui.selectable_value(
                        &mut self.config.appearance,
                        crate::config::Appearance::Dark,
                        "Dark",
                    );
                    ui.selectable_value(
                        &mut self.config.appearance,
                        crate::config::Appearance::Oled,
                        "OLED",
                    );
                    ui.selectable_value(
                        &mut self.config.appearance,
                        crate::config::Appearance::Custom,
                        "Custom",
                    );
                });
                if self.config.appearance == crate::config::Appearance::Custom {
                    ui.horizontal(|ui| {
                        if ui.button("Start from Light").clicked() {
                            self.config.custom_theme = egui::Visuals::light();
                        }
                        if ui.button("Start from Dark").clicked() {
                            self.config.custom_theme = egui::Visuals::dark();
                        }
                    });
                    ui.collapsing("Custom theme colors", |ui| {
                        self.config.custom_theme.ui(ui);
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Selection and bookmark highlight")
                        .on_hover_text("Highlight color across the reader and library.");
                    let mut highlight = self.config.highlight_color.unwrap_or_else(|| {
                        if self.config.appearance == crate::config::Appearance::Custom {
                            self.config.custom_theme.selection.stroke.color
                        } else {
                            egui::Color32::LIGHT_BLUE
                        }
                    });
                    if ui.color_edit_button_srgba(&mut highlight).changed() {
                        self.config.highlight_color = Some(highlight);
                    }
                    if self.config.highlight_color.is_some() && ui.button("Automatic").clicked() {
                        self.config.highlight_color = None;
                    }
                });
                ui.add(
                    egui::Slider::new(&mut self.config.ui_scale, 0.75..=1.5)
                        .step_by(0.05)
                        .text("Interface scale"),
                );
                ui.horizontal(|ui| {
                    ui.label("Text font");
                    egui::ComboBox::from_id_salt("system_text_font")
                        .selected_text(
                            self.config
                                .system_font_family
                                .as_deref()
                                .unwrap_or("Automatic (CJK-aware)"),
                        )
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.config.system_font_family.is_none(),
                                    "Automatic (CJK-aware)",
                                )
                                .clicked()
                            {
                                self.config.system_font_family = None;
                            }
                            for family in crate::ui::system_font_families() {
                                if ui
                                    .selectable_label(
                                        self.config.system_font_family.as_deref()
                                            == Some(family.as_str()),
                                        family.as_str(),
                                    )
                                    .clicked()
                                {
                                    self.config.system_font_family = Some(family.clone());
                                }
                            }
                        });
                });
                ui.checkbox(
                    &mut self.config.show_resume_page_on_thumbnails,
                    "Show saved page number on comic thumbnails",
                );
                });

                ui.collapsing("Reading", |ui| {
                ui.checkbox(
                    &mut self.config.right_to_left,
                    "Read right to left by default",
                );
                ui.checkbox(
                    &mut self.config.arrow_keys_follow_reading_direction,
                    "Horizontal navigation follows reading direction",
                );
                ui.add(
                    egui::Slider::new(
                        &mut self.config.zoom_sensitivity,
                        crate::config::MIN_ZOOM_SENSITIVITY..=crate::config::MAX_ZOOM_SENSITIVITY,
                    )
                    .step_by(0.05)
                    .suffix("x")
                    .text("Wheel zoom sensitivity"),
                )
                .on_hover_text("Controls how quickly the scroll wheel zooms in image view.");
                ui.add(
                    egui::Slider::new(&mut self.config.slideshow_interval_secs, 1.0..=60.0)
                        .step_by(1.0)
                        .suffix(" sec")
                        .text("Slideshow interval"),
                );
                });

                ui.collapsing("Library", |ui| {
                    ui.checkbox(
                        &mut self.config.show_recent_comics,
                        "Show recent comics on Home",
                    );
                    ui.checkbox(
                        &mut self.config.delete_source_after_conversion,
                        "Delete original RAR/7z after successful CBZ conversion",
                    )
                    .on_hover_text(
                        "The original is removed only after conversion and saved path updates succeed.",
                    );
                });
                ui.collapsing("Performance", |ui| {
                    ui.checkbox(
                        &mut self.config.unload_comic_on_navigation,
                        "Unload comic when opening Home or folder browser",
                    )
                    .on_hover_text(
                        "Release the current comic and its in-memory images when leaving the reader.",
                    );
                    ui.add(
                        egui::Slider::new(&mut self.config.read_ahead, 0..=16)
                            .text("Local pages to preload"),
                    )
                    .on_hover_text("Preload pages ahead of the current page. Set to zero to disable.");
                    ui.add(
                        egui::Slider::new(&mut self.config.read_ahead_web, 0..=16)
                            .text("Remote pages to preload"),
                    )
                    .on_hover_text("Limit network downloads ahead of the current page. Set to zero to disable.");
                });
                ui.collapsing("Controls", |ui| {
                    use crate::controls::ControlAction;
                    ui.label("Select a shortcut, then press a key combination to reassign it.");
                    if let Some(action) = self.rebinding_control {
                        ui.horizontal(|ui| {
                            ui.label(format!("Press a key for {}...", action.label()));
                            if ui.button("Cancel").clicked() {
                                self.rebinding_control = None;
                            }
                        });
                        if self.rebinding_control.is_some()
                            && let Some((key, modifiers)) = ctx.input(|input| input.events.iter().find_map(|event| {
                                if let egui::Event::Key { key, modifiers, pressed: true, repeat: false, .. } = event {
                                    Some((*key, *modifiers))
                                } else {
                                    None
                                }
                            }))
                        {
                            match self.config.controls.assign(action, key, modifiers) {
                                Ok(()) => {
                                    self.rebinding_control = None;
                                    self.control_binding_error = None;
                                }
                                Err(error) => self.control_binding_error = Some(error),
                            }
                        }
                    }
                    if let Some(error) = &self.control_binding_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    egui::Grid::new("control_bindings").striped(true).show(ui, |ui| {
                        for &action in ControlAction::ALL {
                            ui.label(action.label());
                            if ui.button(self.config.controls.binding(action).label(ctx)).clicked() {
                                self.rebinding_control = Some(action);
                                self.control_binding_error = None;
                            }
                            ui.end_row();
                        }
                    });
                    if ui.button("Reset Controls").clicked() {
                        self.config.controls = Default::default();
                        self.rebinding_control = None;
                        self.control_binding_error = None;
                    }
                });
                ui.collapsing("Data", |ui| {
                    ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Clear Cache")
                        .on_hover_text("Clear saved cover thumbnails; visible covers may be regenerated.")
                        .clicked()
                    {
                        pending_action = Some(PendingSettingsAction::ClearCache);
                    }
                    if ui
                        .button("Clear History")
                        .on_hover_text("Clear recent comics and saved reading positions. The current page stays open.")
                        .clicked()
                    {
                        pending_action = Some(PendingSettingsAction::ClearHistory);
                    }
                    if ui.button("Reset Settings").clicked() {
                        pending_action = Some(PendingSettingsAction::ResetSettings);
                    }
                    });
                    if let Some(action) = pending_action {
                        let prompt = match action {
                            PendingSettingsAction::ClearCache => "Clear saved cover thumbnails?",
                            PendingSettingsAction::ClearHistory => "Clear recent comics and saved reading positions?",
                            PendingSettingsAction::ResetSettings => "Reset preferences and shortcuts? Bookmarks and history will be kept.",
                        };
                        ui.label(prompt);
                        ui.horizontal(|ui| {
                            if ui.button("Confirm").clicked() {
                                match action {
                                    PendingSettingsAction::ClearCache => {
                                        self.clear_cover_cache();
                                        self.cover_cache_inspection = None;
                                    }
                                    PendingSettingsAction::ClearHistory => {
                                        match clear_history(&mut self.config, crate::cache::resume_cache::clear) {
                                            Ok(()) => history_cleared = true,
                                            Err(error) => {
                                                if let Ok(mut logger) = self.ui_logger.lock() {
                                                    logger.error(error, None);
                                                }
                                            }
                                        }
                                    }
                                    PendingSettingsAction::ResetSettings => {
                                        self.config.reset_preferences();
                                        self.rebinding_control = None;
                                        self.control_binding_error = None;
                                    }
                                }
                                pending_action = None;
                            }
                            if ui.button("Cancel").clicked() {
                                pending_action = None;
                            }
                        });
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui.button("Done").clicked() {
                                close = true;
                            }
                        },
                    );
                });
            });
        });
        if close {
            self.mode = self.settings_return_mode;
            self.rebinding_control = None;
            self.control_binding_error = None;
            pending_action = None;
        }
        self.pending_settings_action = pending_action;

        let mut visual_settings_changed = false;
        if self.config != previous {
            if let Err(error) = self.config.save() {
                self.config = previous.clone();
                if let Ok(mut logger) = self.ui_logger.lock() {
                    let message = if history_cleared {
                        format!(
                            "Saved page positions were cleared, but recent comics could not be saved: {error}"
                        )
                    } else {
                        format!("Failed to save settings: {error}")
                    };
                    logger.error(message, None);
                }
                history_cleared = false;
            } else {
                visual_settings_changed = true;
            }
        }
        if history_cleared {
            self.home_mode.clear_memory_cache();
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.info("Reading history cleared", Some(3));
            }
        }
        if self.config.system_font_family != previous.system_font_family
            && let Err(error) =
                crate::ui::setup_fonts(ctx, self.config.system_font_family.as_deref())
        {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.error(format!("Failed to apply text font: {error}"), None);
            }
            self.config.system_font_family = previous.system_font_family.clone();
            if let Err(error) = self.config.save()
                && let Ok(mut logger) = self.ui_logger.lock()
            {
                logger.error(format!("Failed to restore font settings: {error}"), None);
            }
            if let Err(error) =
                crate::ui::setup_fonts(ctx, self.config.system_font_family.as_deref())
                && let Ok(mut logger) = self.ui_logger.lock()
            {
                logger.error(format!("Failed to restore text font: {error}"), None);
            }
        }

        self.slideshow_interval_secs = self.config.slideshow_interval_secs;
        if visual_settings_changed {
            self.config.apply_appearance(ctx);
            ctx.set_zoom_factor(self.config.ui_scale);
        }
    }

    pub(super) fn show_about(&mut self, ctx: &Context) {
        let mut open = self.show_about;
        let mut close = false;
        egui::Window::new("About Comic Reader")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.heading("Comic Reader");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(8.0);
                ui.label("A focused reader for comic archives, folders, and web comics.");
                ui.label("Supports CBZ/ZIP and folder libraries, with optional RAR and 7z tools.");
                ui.add_space(12.0);
                ui.heading("Keyboard controls");
                ui.label("Change shortcuts in Settings > Controls.");
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        egui::Grid::new("about_keyboard_controls")
                            .num_columns(2)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                for &action in crate::controls::ControlAction::ALL {
                                    ui.label(
                                        egui::RichText::new(
                                            self.config.controls.binding(action).label(ctx),
                                        )
                                        .strong(),
                                    );
                                    ui.label(action.label());
                                    ui.end_row();
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(
                            "In Image View, horizontal navigation can follow the reading direction.",
                        );
                    });
                ui.add_space(12.0);
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        self.show_about = open && !close;
    }
}

fn clear_history(
    config: &mut AppConfig,
    clear_positions: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    clear_positions()?;
    config.recent_comics.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, clear_history};

    #[test]
    fn clearing_history_removes_recents_but_preserves_bookmarks() {
        let mut config = AppConfig::default();
        config.recent_comics = vec!["latest.cbz".into(), "older.cbz".into()];
        config.bookmarks = vec!["favorite.cbz".into()];

        clear_history(&mut config, || Ok(())).unwrap();

        assert!(config.recent_comics.is_empty());
        assert_eq!(config.bookmarks, ["favorite.cbz"]);
    }

    #[test]
    fn failed_position_reset_keeps_recent_comics() {
        let mut config = AppConfig::default();
        config.recent_comics = vec!["latest.cbz".into()];

        assert!(clear_history(&mut config, || Err("reset failed".into())).is_err());
        assert_eq!(config.recent_comics, ["latest.cbz"]);
    }
}
