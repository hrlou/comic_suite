//! On-demand diagnostics for caches, memory, and web archive activity.

use crate::prelude::*;
use egui::{Color32, RichText};

impl CBZViewerApp {
    pub fn display_debug_menu(&mut self, ctx: &egui::Context) {
        if self.show_debug_menu {
            let mut show = self.show_debug_menu;
            egui::Window::new(
                RichText::new("\u{f06e} Debug Info")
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
                    self.debug_thumbnail_cache(ui);
                    ui.separator();
                    self.debug_lru_cache(ui);
                    ui.separator();
                    self.debug_ram_usage(ui);
                });
            });
            self.show_debug_menu = show;
        }
    }

    fn debug_thumbnail_cache(&self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f03e} Thumbnail Cache")
                .color(Color32::from_rgb(255, 200, 0))
                .strong(),
            |ui| {
                let cache = self.thumbnail_mode.thumbnail_cache.lock().unwrap();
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

    fn debug_web_cache_storage(&self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f0ac} Web Cache Storage")
                .color(Color32::from_rgb(100, 220, 180))
                .strong(),
            |ui| {
                let Some(monitor) = self.web_cache_monitor.as_ref() else {
                    ui.label("The current comic does not use a web image cache.");
                    return;
                };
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

    fn debug_lru_cache(&self, ui: &mut egui::Ui) {
        ui.collapsing(
            RichText::new("\u{f07c} Image LRU Cache")
                .color(Color32::from_rgb(0, 220, 255))
                .strong(),
            |ui| {
                let image_lru = self.image_lru.lock().unwrap();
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
                            let bytes = (w as usize) * (h as usize) * 4; // RGBA8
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
        let pid = sysinfo::get_current_pid().unwrap();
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
