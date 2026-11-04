//! Welcome screen and cover previews for the recent-comics list.

use super::CBZViewerApp;
use crate::prelude::*;
use std::{path::PathBuf, process::Command};

#[derive(Clone)]
pub(crate) enum RecentCover {
    Loading,
    Ready { size: [usize; 2], rgba: Vec<u8> },
    Failed(String),
}

impl CBZViewerApp {
    pub(crate) fn display_home(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Welcome to Comic Reader");
                    ui.label("Open a comic archive or a folder of images to get started.");
                    ui.add_space(24.0);

                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 2.0 * 230.0 - 20.0).max(0.0) * 0.5);
                        let comic = open_tile(ui, "\u{f1c6}", "Open a comic");
                        if comic.clicked() {
                            self.on_open_comic = true;
                        }
                        ui.add_space(20.0);
                        let folder = open_tile(ui, "\u{f07b}", "Open a folder");
                        if folder.clicked() {
                            self.on_open_folder = true;
                        }
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 230.0).max(0.0) * 0.5);
                        let traverse = open_tile(ui, "\u{f07b}", "Traverse");
                        if traverse.clicked() {
                            self.mode = crate::modes::ReaderMode::FolderBrowser;
                        }
                    });
                });

                ui.add_space(28.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.heading("Recent comics");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.config.recent_comics.is_empty()
                            && ui.small_button("Clear history").clicked()
                        {
                            let previous = std::mem::take(&mut self.config.recent_comics);
                            match self.config.save() {
                                Ok(()) => {
                                    self.recent_cover_images.lock().unwrap().clear();
                                    self.recent_cover_textures.clear();
                                }
                                Err(error) => {
                                    self.config.recent_comics = previous;
                                    if let Ok(mut logger) = self.ui_logger.lock() {
                                        logger.error(
                                            format!("Failed to clear recent comics: {error}"),
                                            None,
                                        );
                                    }
                                }
                            }
                        }
                    });
                });

                let recent_paths = self.config.recent_comics.clone();
                if recent_paths.is_empty() {
                    ui.add_space(8.0);
                    ui.label("Comics you open will appear here.");
                } else {
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        for recent in &recent_paths {
                            let path = PathBuf::from(recent);
                            self.ensure_recent_cover(&path, ctx);
                            if self.draw_recent_card(ui, &path, ctx, false) {
                                self.new_page = Some(path);
                            }
                            ui.add_space(12.0);
                        }
                    });
                }
            });
        });
    }

    pub(crate) fn ensure_recent_cover(&self, path: &PathBuf, ctx: &egui::Context) {
        {
            let mut covers = self.recent_cover_images.lock().unwrap();
            if covers.contains_key(path) {
                return;
            }
            covers.insert(path.clone(), RecentCover::Loading);
        }

        let path = path.clone();
        let covers = Arc::clone(&self.recent_cover_images);
        let semaphore = Arc::clone(&self.recent_cover_semaphore);
        let ctx = ctx.clone();
        let logger = Arc::clone(&self.ui_logger);
        tokio::spawn(async move {
            let result = async {
                let _permit = semaphore
                    .acquire()
                    .await
                    .map_err(|error| format!("Cover loader stopped: {error}"))?;
                let cover_path = path.clone();
                tokio::task::spawn_blocking(move || {
                    let cached =
                        crate::cache::thumbnail_cache::load_or_generate(&cover_path, || {
                            generate_recent_thumbnail(&cover_path)
                        })?;
                    let image = image::load_from_memory(&cached.bytes)
                        .map_err(|error| error.to_string())?
                        .thumbnail(240, 180)
                        .to_rgba8();
                    Ok::<_, String>((
                        RecentCover::Ready {
                            size: [image.width() as usize, image.height() as usize],
                            rgba: image.into_raw(),
                        },
                        cached.warning,
                    ))
                })
                .await
                .map_err(|error| format!("Cover image worker failed: {error}"))?
            }
            .await;

            match result {
                Ok((cover, warning)) => {
                    if let Some(warning) = warning
                        && let Ok(mut logger) = logger.lock()
                    {
                        logger.warn(warning, None);
                    }
                    covers.lock().unwrap().insert(path, cover);
                }
                Err(error) => {
                    if let Ok(mut logger) = logger.lock() {
                        logger.warn(format!("Could not load recent comic cover: {error}"), None);
                    }
                    covers
                        .lock()
                        .unwrap()
                        .insert(path, RecentCover::Failed(error));
                }
            }
            ctx.request_repaint();
        });
    }

    pub(crate) fn draw_recent_card(
        &mut self,
        ui: &mut egui::Ui,
        path: &PathBuf,
        ctx: &egui::Context,
        selected: bool,
    ) -> bool {
        let cover = self.recent_cover_for(path, ctx);

        let recent = path.to_string_lossy();
        let title = path
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(recent.as_ref())
            });
        let hover_text = match &cover {
            RecentCover::Failed(error) => format!("Cover unavailable: {error}"),
            _ => format!("Open {}", path.display()),
        };
        let card_size = egui::vec2(220.0, 258.0);
        let card = ui.allocate_ui_with_layout(
            card_size,
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                egui::Frame::group(ui.style())
                    .fill(if selected {
                        ui.visuals().selection.bg_fill
                    } else {
                        ui.visuals().widgets.noninteractive.bg_fill
                    })
                    .show(ui, |ui| {
                        ui.set_min_size(card_size - ui.spacing().item_spacing);
                        ui.vertical_centered(|ui| {
                            let cover_area = egui::vec2(188.0, 174.0);
                            ui.allocate_ui_with_layout(
                                cover_area,
                                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| match &cover {
                                    RecentCover::Ready { .. } => {
                                        if let Some(texture) = self.recent_cover_textures.get(path)
                                        {
                                            ui.add(
                                                egui::Image::new(texture)
                                                    .max_size(egui::vec2(180.0, 166.0)),
                                            );
                                        }
                                    }
                                    RecentCover::Loading => {
                                        ui.spinner();
                                    }
                                    RecentCover::Failed(_) => {
                                        ui.label(
                                            egui::RichText::new("\u{f1c6}")
                                                .font(egui::FontId::proportional(44.0)),
                                        );
                                        ui.label("Cover unavailable");
                                    }
                                },
                            );
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(egui::RichText::new(title).strong())
                                    .truncate()
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                            ui.add(
                                egui::Label::new(egui::RichText::new(recent.as_ref()).small())
                                    .truncate()
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                        });
                    });
            },
        );
        ui.interact(
            card.response.rect,
            egui::Id::new(("recent_comic_card", path)),
            egui::Sense::click(),
        )
        .on_hover_text(hover_text)
        .clicked()
    }

    pub(crate) fn draw_recent_grid_tile(
        &mut self,
        ui: &mut egui::Ui,
        path: &PathBuf,
        ctx: &egui::Context,
        rect: egui::Rect,
        selected: bool,
    ) -> bool {
        let cover = self.recent_cover_for(path, ctx);
        let title = path.file_stem().or_else(|| path.file_name()).map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into(),
        );
        let fill = if selected {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.noninteractive.bg_fill
        };
        ui.painter().rect_filled(rect, 5.0, fill);
        ui.painter().rect_stroke(
            rect,
            5.0,
            egui::Stroke::new(
                if selected { 2.0_f32 } else { 1.0_f32 },
                if selected {
                    ui.visuals().selection.stroke.color
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke.color
                },
            ),
            egui::StrokeKind::Inside,
        );

        let image_area = egui::Rect::from_min_max(
            rect.min + egui::vec2(8.0, 8.0),
            egui::pos2(rect.max.x - 8.0, rect.max.y - 36.0),
        );
        match cover {
            RecentCover::Ready { .. } => {
                if let Some(texture) = self.recent_cover_textures.get(path) {
                    let fitted = crate::modes::grid::fit_thumbnail_rect(
                        image_area,
                        texture.size()[0] as f32,
                        texture.size()[1] as f32,
                        image_area.width().min(image_area.height()),
                    );
                    ui.painter().image(
                        texture.id(),
                        fitted,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
            }
            RecentCover::Loading => {
                ui.painter().rect_filled(
                    image_area,
                    4.0,
                    ui.visuals().widgets.noninteractive.bg_fill,
                );
                let placeholder_painter = ui.painter().with_clip_rect(image_area);
                placeholder_painter.text(
                    egui::pos2(image_area.center().x, image_area.center().y - 10.0),
                    egui::Align2::CENTER_CENTER,
                    "\u{f1c6}",
                    egui::FontId::proportional(36.0),
                    ui.visuals().weak_text_color(),
                );
                placeholder_painter.text(
                    egui::pos2(image_area.center().x, image_area.center().y + 22.0),
                    egui::Align2::CENTER_CENTER,
                    "Loading cover",
                    egui::FontId::proportional(12.0),
                    ui.visuals().weak_text_color(),
                );
            }
            RecentCover::Failed(_) => {
                ui.painter().text(
                    image_area.center(),
                    egui::Align2::CENTER_CENTER,
                    "\u{f1c6}",
                    egui::FontId::proportional(42.0),
                    ui.visuals().text_color(),
                );
            }
        }
        ui.painter().with_clip_rect(rect.shrink(6.0)).text(
            egui::pos2(rect.center().x, rect.max.y - 6.0),
            egui::Align2::CENTER_BOTTOM,
            title,
            egui::FontId::proportional(14.0),
            ui.visuals().text_color(),
        );

        ui.interact(
            rect,
            egui::Id::new(("recent_comic_grid_tile", path)),
            egui::Sense::click(),
        )
        .on_hover_text(format!("Open {}", path.display()))
        .clicked()
    }

    fn recent_cover_for(&mut self, path: &PathBuf, ctx: &egui::Context) -> RecentCover {
        let cover = self
            .recent_cover_images
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .unwrap_or(RecentCover::Loading);

        if let RecentCover::Ready { size, rgba } = &cover
            && !self.recent_cover_textures.contains_key(path)
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(*size, rgba);
            let texture = ctx.load_texture(
                format!("recent-cover-{}", path.display()),
                image,
                egui::TextureOptions::default(),
            );
            self.recent_cover_textures.insert(path.clone(), texture);
        }

        cover
    }
}

fn generate_recent_thumbnail(path: &PathBuf) -> Result<Vec<u8>, String> {
    let thumbgen = thumbgen_executable()?;
    let output_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let output_path = output_dir.path().join("cover.jpg");

    let mut command = Command::new(thumbgen);
    command.arg(path).arg(&output_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }

    let output = command
        .output()
        .map_err(|error| format!("Failed to launch comic_thumbgen: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let details = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(format!(
            "comic_thumbgen failed for {} ({}): {}",
            path.display(),
            output.status,
            details
        ));
    }

    std::fs::read(&output_path)
        .map_err(|error| format!("comic_thumbgen did not write its thumbnail: {error}"))
}

fn thumbgen_executable() -> Result<PathBuf, String> {
    let executable_name = if cfg!(windows) {
        "comic_thumbgen.exe"
    } else {
        "comic_thumbgen"
    };

    if let Ok(reader_executable) = std::env::current_exe()
        && let Some(directory) = reader_executable.parent()
    {
        let sibling = directory.join(executable_name);
        if sibling.is_file() {
            return Ok(sibling);
        }
    }

    which::which(executable_name).map_err(|error| {
        format!("comic_thumbgen was not found beside the reader or on PATH: {error}")
    })
}

fn open_tile(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    let response = ui.add_sized(
        egui::vec2(230.0, 104.0),
        egui::Button::new(egui::RichText::new(icon).font(egui::FontId::proportional(46.0))),
    );
    ui.painter().text(
        response.rect.center() + egui::vec2(0.0, 33.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(16.0),
        ui.visuals().text_color(),
    );
    response.on_hover_text(label)
}
