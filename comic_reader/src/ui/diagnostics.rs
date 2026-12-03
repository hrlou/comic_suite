//! On-demand diagnostics for caches, memory, and web archive activity.

use crate::prelude::*;
use egui::{Color32, RichText};

impl CBZViewerApp {
    pub fn display_diagnostics(&mut self, ctx: &egui::Context) {
        if self.show_diagnostics {
            let mut show = self.show_diagnostics;
            egui::Window::new(
                RichText::new("\u{f06e} Diagnostics")
                    .color(Color32::from_rgb(0, 180, 255))
                    .heading(),
            )
            .open(&mut show)
            .resizable(true)
            .vscroll(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.debug_network_usage(ui);
                    ui.separator();
                    self.debug_web_cache_storage(ui);
                    ui.separator();
                    self.diagnostics_cover_cache(ui);
                    ui.separator();
                    self.debug_thumbnail_cache(ui);
                    ui.separator();
                    self.debug_lru_cache(ui);
                    ui.separator();
                    self.debug_ram_usage(ui);
                });
            });
            self.show_diagnostics = show;
        }
    }

    fn debug_thumbnail_cache(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f03e} Thumbnail Cache")
                .color(Color32::from_rgb(255, 200, 0))
                .strong(),
            |ui| {
                if ui.button("Clear thumbnail cache").clicked() {
                    self.thumbnail_mode.clear_cache();
                    crate::modes::thumbnail_mode::clear_grid_texture_cache(ui.ctx());
                    ui.ctx().request_repaint();
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.info(
                            "Page thumbnail cache cleared; visible pages may reload.",
                            None,
                        );
                    }
                }
                let cache = match self.thumbnail_mode.thumbnail_cache.lock() {
                    Ok(cache) => cache,
                    Err(_) => {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            "Thumbnail cache lock failed.",
                        );
                        return;
                    }
                };
                ui.label(
                    RichText::new(format!("Entries: {}", cache.len())).color(Color32::LIGHT_BLUE),
                );
                let mut total_thumb_bytes = 0usize;

                egui::Grid::new("thumb_cache_grid")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(RichText::new("\u{0023} Page").strong());
                        ui.label(RichText::new("\u{f545} Size").strong());
                        ui.label(RichText::new("\u{f0c7} Bytes").strong());
                        ui.label(RichText::new("\u{f1b2} MB").strong());
                        ui.end_row();

                        for (k, v) in cache.iter() {
                            let bytes = v.as_bytes().len();
                            total_thumb_bytes += bytes;
                            ui.label(RichText::new(format!("{k}")).color(Color32::YELLOW));
                            ui.label(format!("{}x{}", v.width(), v.height()));
                            ui.label(
                                RichText::new(format!("{}", bytes)).color(Color32::LIGHT_GREEN),
                            );
                            ui.label(format!("{:.2}", bytes as f64 / (1024.0 * 1024.0)));
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "\u{f1ec} Total: {} bytes ({:.2} MB)",
                        total_thumb_bytes,
                        total_thumb_bytes as f64 / (1024.0 * 1024.0)
                    ))
                    .color(Color32::from_rgb(0, 200, 0))
                    .strong(),
                );
            },
        );
    }

    fn debug_network_usage(&self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f0ac} Network Usage")
                .color(Color32::from_rgb(100, 220, 180))
                .strong(),
            |ui| {
                let Some(monitor) = self.web_cache_monitor.as_ref() else {
                    ui.label("The current comic does not use a web image cache.");
                    return;
                };
                let stats = monitor.snapshot();
                if stats.active_requests > 0 {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(250));
                }
                ui.label(format!(
                    "Image data downloaded this session: {} ({} bytes)",
                    Self::format_size(stats.network_bytes_downloaded),
                    stats.network_bytes_downloaded
                ));
                ui.label("Counts downloaded image payloads; excludes HTTP headers and cache hits.");
                ui.label(format!("Active image requests: {}", stats.active_requests));
                if stats.active_requests > 0 {
                    ui.label("Usage updates as each image download completes.");
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(250));
                }
            },
        );
    }

    fn debug_web_cache_storage(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f0ac} Web Cache Storage")
                .color(Color32::from_rgb(100, 220, 180))
                .strong(),
            |ui| {
                let Some(monitor) = self.web_cache_monitor.as_ref() else {
                    ui.label("The current comic does not use a web image cache.");
                    return;
                };
                if ui.button("Clear web cache").clicked() {
                    let result = monitor.clear();
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        match result {
                            Ok(()) => logger
                                .info("Web cache cleared; active downloads may refill it.", None),
                            Err(error) => {
                                logger.error(format!("Could not clear web cache: {error}"), None)
                            }
                        }
                    }
                }
                let stats = monitor.snapshot();
                ui.label(format!(
                    "Cached images: {} ({}; {} bytes)",
                    stats.cached_images,
                    Self::format_size(stats.cached_bytes),
                    stats.cached_bytes
                ));
                if let Some(directory) = stats.cache_directory {
                    ui.label("Storage: temporary files (removed when this comic is closed)");
                    ui.label(format!("Cache directory: {}", directory.display()));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(500));
                } else {
                    ui.label("Storage: in memory (removed when this comic is closed)");
                }
            },
        );
    }

    fn debug_lru_cache(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f07c} Image LRU Cache")
                .color(Color32::from_rgb(0, 220, 255))
                .strong(),
            |ui| {
                if ui.button("Clear decoded images").clicked() {
                    self.clear_decoded_images(ui.ctx());
                    if let Ok(mut logger) = self.ui_logger.lock() {
                        logger.info(
                            "Decoded image cache cleared; visible pages may reload.",
                            None,
                        );
                    }
                }
                let image_lru = match self.image_lru.lock() {
                    Ok(cache) => cache,
                    Err(_) => {
                        ui.colored_label(ui.visuals().error_fg_color, "Image cache lock failed.");
                        return;
                    }
                };
                ui.label("Image data size; animated pages include their frame textures.");
                ui.label(
                    RichText::new(format!("Entries: {}", image_lru.len()))
                        .color(Color32::LIGHT_BLUE),
                );
                let mut total_lru_bytes = 0usize;

                egui::Grid::new("lru_cache_grid")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(RichText::new("\u{0023} Page").strong());
                        ui.label(RichText::new("\u{f545} Size").strong());
                        ui.label(RichText::new("\u{f0c7} Bytes").strong());
                        ui.label(RichText::new("\u{f1b2} MB").strong());
                        ui.end_row();

                        for (k, v) in image_lru.iter() {
                            let (w, h) = v.image.dimensions();
                            let bytes = match &v.image {
                                PageImage::Static(image) | PageImage::StaticUnadjusted(image) => {
                                    image.as_bytes().len()
                                }
                                PageImage::AnimatedGif { frames, .. } => {
                                    frames.iter().map(egui::TextureHandle::byte_size).sum()
                                }
                                #[cfg(feature = "webp_animation")]
                                PageImage::AnimatedWebP { frames, .. } => {
                                    frames.iter().map(egui::TextureHandle::byte_size).sum()
                                }
                            };
                            total_lru_bytes += bytes;
                            ui.label(RichText::new(format!("{k}")).color(Color32::YELLOW));
                            ui.label(format!("{}x{}", w, h));
                            ui.label(
                                RichText::new(format!("{}", bytes)).color(Color32::LIGHT_GREEN),
                            );
                            ui.label(format!("{:.2}", bytes as f64 / (1024.0 * 1024.0)));
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "\u{f1ec} Total: {} bytes ({:.2} MB)",
                        total_lru_bytes,
                        total_lru_bytes as f64 / (1024.0 * 1024.0)
                    ))
                    .color(Color32::from_rgb(0, 200, 0))
                    .strong(),
                );
            },
        );
    }

    fn clear_decoded_images(&mut self, ctx: &egui::Context) {
        self.image_lru = new_image_cache(CACHE_SIZE);
        self.loading_pages = Arc::new(Mutex::new(HashSet::new()));
        self.failed_pages = Arc::new(Mutex::new(std::collections::HashMap::new()));
        self.image_view_mode.texture_cache.clear();
        ctx.request_repaint();
    }

    fn diagnostics_cover_cache(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Cover Thumbnail Cache", |ui| {
            ui.label("Saved covers may be regenerated while browsing.");
            ui.horizontal(|ui| {
                if ui.button("Inspect saved covers").clicked() {
                    self.cover_cache_inspection = Some(crate::cache::thumbnail_cache::inspect());
                }
                if ui.button("Clear saved covers").clicked() {
                    self.clear_cover_cache();
                    self.cover_cache_inspection = Some(crate::cache::thumbnail_cache::inspect());
                    ui.ctx().request_repaint();
                }
            });
            if let Some(result) = &self.cover_cache_inspection {
                match result {
                    Ok(stats) => {
                        ui.label(format!("Directory: {}", stats.directory.display()));
                        ui.label(format!("Files: {} ({} bytes)", stats.files, stats.bytes));
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
            }
        });
    }

    pub(crate) fn clear_cover_cache(&mut self) {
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

    pub fn display_message_log(&mut self, ctx: &egui::Context) {
        if !self.show_message_log {
            return;
        }
        let mut show = self.show_message_log;
        egui::Window::new("Message Log")
            .open(&mut show)
            .resizable(true)
            .default_width(650.0)
            .default_height(350.0)
            .show(ctx, |ui| {
                ui.label(
                    "Reader and archive messages for this session (latest 1,000). Times are UTC.",
                );
                if ui.button("Clear log").clicked()
                    && let Err(error) = crate::ui::log::clear_session_entries()
                {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                match crate::ui::log::session_entries() {
                    Ok(entries) => {
                        if entries.is_empty() {
                            ui.label("No messages recorded.");
                        }
                        egui::ScrollArea::vertical()
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for entry in entries {
                                    let seconds = entry
                                        .time
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map_or(0, |time| time.as_secs() % 86_400);
                                    let color = match entry.level {
                                        log::Level::Error => ui.visuals().error_fg_color,
                                        log::Level::Warn => ui.visuals().warn_fg_color,
                                        _ => ui.visuals().text_color(),
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(format!(
                                            "{:02}:{:02}:{:02}",
                                            seconds / 3600,
                                            seconds / 60 % 60,
                                            seconds % 60
                                        ));
                                        ui.colored_label(color, entry.level.as_str());
                                        ui.label(&entry.message).on_hover_text(&entry.target);
                                    });
                                }
                            });
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            });
        self.show_message_log = show;
    }

    fn debug_ram_usage(&self, ui: &mut egui::Ui) {
        ui.heading(
            RichText::new("\u{f5dc} RAM Usage")
                .color(Color32::from_rgb(255, 100, 100))
                .strong(),
        );
        let mut sys = match sysinfo::System::new() {
            Ok(sys) => sys,
            Err(error) => {
                ui.colored_label(
                    Color32::RED,
                    format!("Unable to get process memory info: {error}"),
                );
                return;
            }
        };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let pid = match sysinfo::get_current_pid() {
            Ok(pid) => pid,
            Err(error) => {
                ui.colored_label(Color32::RED, format!("Unable to get process ID: {error}"));
                return;
            }
        };
        if let Some(proc) = sys.process(pid) {
            ui.label(
                RichText::new(format!(
                    "Process memory: {:.2} MB",
                    proc.memory() as f64 / 1024.0 / 1024.0
                ))
                .color(Color32::LIGHT_RED)
                .strong(),
            );
        } else {
            ui.label(RichText::new("Unable to get process memory info.").color(Color32::RED));
        }
    }

    fn format_size(bytes: u64) -> String {
        const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
        let mut size = bytes as f64;
        let mut unit = 0;
        while size >= 1024.0 && unit < UNITS.len() - 1 {
            size /= 1024.0;
            unit += 1;
        }
        format!("{size:.2} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_decoded_cache_isolates_in_flight_loads_and_preserves_reader_state() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.current_page = 4;
        app.image_view_mode.zoom = 2.0;
        let old_cache = app.image_lru.clone();
        let old_loading = app.loading_pages.clone();
        let old_failures = app.failed_pages.clone();
        old_loading.lock().unwrap().insert(4);
        old_failures.lock().unwrap().insert(4, Instant::now());

        app.clear_decoded_images(&ctx);

        assert!(!Arc::ptr_eq(&old_cache, &app.image_lru));
        assert!(!Arc::ptr_eq(&old_loading, &app.loading_pages));
        assert!(!Arc::ptr_eq(&old_failures, &app.failed_pages));
        assert!(app.loading_pages.lock().unwrap().is_empty());
        assert!(app.failed_pages.lock().unwrap().is_empty());
        assert_eq!(app.current_page, 4);
        assert_eq!(app.image_view_mode.zoom, 2.0);
    }

    #[test]
    fn diagnostics_and_message_log_windows_render() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.show_diagnostics = true;
        app.show_message_log = true;
        ctx.run_ui(egui::RawInput::default(), |_ui| {
            app.display_diagnostics(&ctx);
            app.display_message_log(&ctx);
        })
        .drop_without_applying_deltas();
        assert!(app.show_diagnostics);
        assert!(app.show_message_log);
    }
}
