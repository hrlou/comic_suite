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
        let previous = self.config.clone();
        let mut open = self.show_settings;
        let mut close = false;
        egui::Window::new("Preferences")
            .open(&mut open)
            .default_width(420.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.heading("Appearance");
                ui.horizontal(|ui| {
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
                ui.label("Choose an installed font with the glyphs you need. Font Awesome remains reserved for icons.");

                ui.add_space(12.0);
                ui.heading("Reading");
                ui.checkbox(
                    &mut self.config.show_recent_comics,
                    "Show recent comics on Home",
                );
                ui.checkbox(
                    &mut self.config.right_to_left,
                    "Read right to left by default",
                );
                ui.checkbox(
                    &mut self.config.arrow_keys_follow_reading_direction,
                    "Arrow keys follow reading direction",
                );
                ui.add(
                    egui::Slider::new(&mut self.config.slideshow_interval_secs, 1.0..=60.0)
                        .step_by(1.0)
                        .suffix(" sec")
                        .text("Slideshow interval"),
                );

                ui.add_space(12.0);
                ui.heading("Web comics");
                let cache = ui.checkbox(
                    &mut self.config.web_cache_to_temp_files,
                    "Store downloaded pages in temporary files",
                );
                cache.on_hover_text(
                    "Uses less memory for remote comics. Applies to comics opened after changing this setting.",
                );
                ui.label("Cached pages are removed when the comic is closed.");

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Clear Cache")
                        .on_hover_text("Clear saved cover thumbnails; visible covers may be regenerated.")
                        .clicked()
                    {
                        match crate::cache::thumbnail_cache::clear() {
                            Ok(()) => {
                                self.home_mode.clear_memory_cache();
                                if let Ok(mut logger) = self.ui_logger.lock() {
                                    logger.info("Cover thumbnail cache cleared", Some(3));
                                }
                            }
                            Err(error) => {
                                if let Ok(mut logger) = self.ui_logger.lock() {
                                    logger.error(error, None);
                                }
                            }
                        }
                    }
                    if ui.button("Reset Settings").clicked() {
                        self.config = AppConfig::default();
                    }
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
        self.show_settings = open && !close;

        let mut visual_settings_changed = false;
        if self.config != previous {
            if let Err(error) = self.config.save() {
                self.config = previous.clone();
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.error(format!("Failed to save settings: {error}"), None);
                }
            } else {
                visual_settings_changed = true;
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
            self.config.appearance.apply(ctx);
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
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        egui::Grid::new("about_keyboard_controls")
                            .num_columns(2)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                for (keys, description) in [
                                    ("H", "Go to Home from any mode"),
                                    ("T", "Open Traverse (folder browser) from any mode"),
                                    ("Y", "Return to the current comic's Image View"),
                                    ("Arrow keys", "Navigate pages or move the selection"),
                                    ("F", "Toggle dual-page mode"),
                                    ("Space / Esc (Image View)", "Switch to Thumbnail Grid"),
                                    ("Esc (Thumbnail Grid)", "Return to Folder Browser"),
                                    ("Enter", "Open the selected Home, folder, or thumbnail item"),
                                    ("Esc (Folder View)", "Go up; at the root, return Home"),
                                    ("Backspace (Folder View)", "Go to the parent folder"),
                                    ("+ / =", "Increase grid thumbnail size"),
                                    ("-", "Decrease grid thumbnail size"),
                                    ("Ctrl + S", "Save the current page"),
                                ] {
                                    ui.label(egui::RichText::new(keys).strong());
                                    ui.label(description);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(
                            "In Image View, left/right follows the selected reading direction. \
                             In grid and folder views, arrow keys move the selection.",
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
