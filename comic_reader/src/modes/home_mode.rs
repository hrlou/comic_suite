//! Home screen, recent-comic grid, and persistent cover previews.

use crate::{
    config::AppConfig,
    modes::grid::{GridLayout, move_grid_selection, show_grid_rows_content, update_grid_zoom},
    plugins::PluginMetadata,
    prelude::*,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone)]
pub(crate) enum RecentCover {
    Loading,
    Ready { size: [usize; 2], rgba: Arc<[u8]> },
    Failed(String),
    Missing,
}

#[derive(Clone)]
pub(crate) struct HomeMode {
    recent_cover_images: Arc<Mutex<HashMap<PathBuf, RecentCover>>>,
    recent_cover_textures: HashMap<PathBuf, TextureHandle>,
    recent_cover_semaphore: Arc<tokio::sync::Semaphore>,
    cover_generation: Arc<AtomicU64>,
    focus: HomeFocus,
    plugins: Vec<PluginMetadata>,
    active_plugin: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HomeFocus {
    #[default]
    BrowseFolders,
    OpenComic,
    OpenFolder,
    Bookmark(usize),
    Recent(usize),
}

impl Default for HomeMode {
    fn default() -> Self {
        Self {
            recent_cover_images: Arc::new(Mutex::new(HashMap::new())),
            recent_cover_textures: HashMap::new(),
            recent_cover_semaphore: Arc::new(tokio::sync::Semaphore::new(3)),
            cover_generation: Arc::new(AtomicU64::new(0)),
            focus: HomeFocus::OpenComic,
            plugins: Vec::new(),
            active_plugin: None,
        }
    }
}

pub(crate) enum HomeAction {
    None,
    OpenComic,
    OpenFolder,
    BrowseFolders,
    OpenRecent(PathBuf),
    OpenBookmark(PathBuf),
    OpenPlugin(PluginMetadata),
}

impl HomeMode {
    pub(crate) fn set_plugins(&mut self, plugins: Vec<PluginMetadata>) {
        self.plugins = plugins;
    }

    pub(crate) fn set_active_plugin(&mut self, name: Option<String>) {
        self.active_plugin = name;
    }

    pub(crate) fn show(
        &mut self,
        root_ui: &mut egui::Ui,
        config: &mut AppConfig,
        logger: Arc<Mutex<UiLogger>>,
    ) -> HomeAction {
        let ctx = root_ui.ctx().clone();
        let ctx = &ctx;
        let mut action = HomeAction::None;
        let bookmark_paths = config.bookmarks.clone();
        let recent_paths = if config.show_recent_comics {
            config.recent_comics.clone()
        } else {
            Vec::new()
        };
        let mut focus = match self.focus {
            HomeFocus::Bookmark(_) if bookmark_paths.is_empty() => {
                if recent_paths.is_empty() {
                    HomeFocus::BrowseFolders
                } else {
                    HomeFocus::Recent(0)
                }
            }
            HomeFocus::Bookmark(index) => HomeFocus::Bookmark(index.min(bookmark_paths.len() - 1)),
            HomeFocus::Recent(_) if recent_paths.is_empty() => {
                if bookmark_paths.is_empty() {
                    HomeFocus::BrowseFolders
                } else {
                    HomeFocus::Bookmark(bookmark_paths.len() - 1)
                }
            }
            HomeFocus::Recent(index) => HomeFocus::Recent(index.min(recent_paths.len() - 1)),
            focus => focus,
        };
        egui::CentralPanel::default().show(root_ui, |ui| {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.heading("Welcome to Comic Reader");
                ui.label("Open a comic archive or a folder of images to get started.");
                ui.add_space(16.0);

                ui.horizontal(|ui| {
                    let tile_width = ((ui.available_width() - 24.0) / 3.0).clamp(120.0, 230.0);
                    ui.add_space((ui.available_width() - 3.0 * tile_width - 24.0).max(0.0) * 0.5);
                    if open_tile(
                        ui,
                        "\u{f14e}",
                        "Browse",
                        focus == HomeFocus::BrowseFolders,
                        tile_width,
                    )
                    .clicked()
                    {
                        focus = HomeFocus::BrowseFolders;
                        action = HomeAction::BrowseFolders;
                    }
                    ui.add_space(12.0);
                    if open_tile(
                        ui,
                        "\u{f1c6}",
                        "Open a comic",
                        focus == HomeFocus::OpenComic,
                        tile_width,
                    )
                    .clicked()
                    {
                        focus = HomeFocus::OpenComic;
                        action = HomeAction::OpenComic;
                    }
                    ui.add_space(12.0);
                    if open_tile(
                        ui,
                        "\u{f07b}",
                        "Open a folder",
                        focus == HomeFocus::OpenFolder,
                        tile_width,
                    )
                    .clicked()
                    {
                        focus = HomeFocus::OpenFolder;
                        action = HomeAction::OpenFolder;
                    }
                });
            });

            let (zoom, _) = update_grid_zoom(ctx);
            let layout = GridLayout::new(ui.available_width(), zoom);
            use crate::controls::{ControlAction, pressed};
            let (left, right, up, down, enter) = (
                pressed(ctx, ControlAction::Left),
                pressed(ctx, ControlAction::Right),
                pressed(ctx, ControlAction::Up),
                pressed(ctx, ControlAction::Down),
                pressed(ctx, ControlAction::Select),
            );
            if !ctx.egui_wants_keyboard_input() {
                focus = move_home_focus(
                    focus,
                    bookmark_paths.len(),
                    recent_paths.len(),
                    layout.columns,
                    left,
                    right,
                    up,
                    down,
                );
                if enter {
                    action = match focus {
                        HomeFocus::OpenComic => HomeAction::OpenComic,
                        HomeFocus::OpenFolder => HomeAction::OpenFolder,
                        HomeFocus::BrowseFolders => HomeAction::BrowseFolders,
                        HomeFocus::Bookmark(index) => bookmark_paths
                            .get(index)
                            .map(|path| HomeAction::OpenBookmark(PathBuf::from(path)))
                            .unwrap_or(HomeAction::None),
                        HomeFocus::Recent(index) => recent_paths
                            .get(index)
                            .map(|path| HomeAction::OpenRecent(PathBuf::from(path)))
                            .unwrap_or(HomeAction::None),
                    };
                }
            }

            egui::ScrollArea::vertical()
                .id_salt("home_collections")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !self.plugins.is_empty() {
                        ui.add_space(12.0);
                        ui.separator();
                        ui.heading("Plugins");
                        ui.horizontal_wrapped(|ui| {
                            for plugin in &self.plugins {
                                let button = egui::Button::new(format!(
                                    "{}\nv{}",
                                    plugin.name, plugin.version
                                ))
                                .selected(self.active_plugin.as_deref() == Some(&plugin.name));
                                if ui.add(button).clicked() {
                                    action = HomeAction::OpenPlugin(plugin.clone());
                                }
                            }
                        });
                    }

                    if !bookmark_paths.is_empty() {
                        ui.add_space(12.0);
                        ui.separator();
                        ui.heading("Bookmarks");
                        ui.push_id("home_bookmarks_grid", |ui| {
                            show_grid_rows_content(
                                ui,
                                bookmark_paths.len(),
                                &layout,
                                false,
                                |ui, index, rect| {
                                    ui.push_id(index, |ui| {
                                        let path = PathBuf::from(&bookmark_paths[index]);
                                        let selected = focus == HomeFocus::Bookmark(index);
                                        if selected {
                                            ui.scroll_to_rect(rect, Some(egui::Align::Center));
                                        }
                                        if pointer_moved(ctx) && ui.rect_contains_pointer(rect) {
                                            focus = HomeFocus::Bookmark(index);
                                        }
                                        let clicked = if !is_missing_local_path(&path)
                                            && path.is_dir()
                                            && !crate::modes::folder_browser::is_comic_folder(&path)
                                        {
                                            self.draw_folder_tile(ui, &path, rect, selected)
                                        } else {
                                            if !is_missing_local_path(&path) {
                                                self.ensure_recent_cover(
                                                    &path,
                                                    ctx,
                                                    Arc::clone(&logger),
                                                );
                                            }
                                            self.draw_recent_grid_tile(
                                                ui,
                                                &path,
                                                ctx,
                                                rect,
                                                selected,
                                                config.appearance
                                                    == crate::config::Appearance::Oled,
                                                config.show_resume_page_on_thumbnails,
                                            )
                                        };
                                        draw_bookmark_toggle(
                                            ui,
                                            rect,
                                            &path,
                                            config,
                                            Arc::clone(&logger),
                                        );
                                        if clicked {
                                            focus = HomeFocus::Bookmark(index);
                                            action = HomeAction::OpenBookmark(path);
                                        }
                                    });
                                },
                            );
                        });
                    }

                    if config.show_recent_comics {
                        ui.add_space(12.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.heading("Recent comics");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !config.recent_comics.is_empty()
                                        && ui.small_button("Clear Recents").clicked()
                                    {
                                        let previous = std::mem::take(&mut config.recent_comics);
                                        match config.save() {
                                            Ok(()) => {
                                                self.recent_cover_images.lock().unwrap().clear();
                                                self.recent_cover_textures.clear();
                                                focus = HomeFocus::OpenComic;
                                            }
                                            Err(error) => {
                                                config.recent_comics = previous;
                                                if let Ok(mut logger) = logger.lock() {
                                                    logger.error(
                                                        format!(
                                                            "Failed to clear recent comics: {error}"
                                                        ),
                                                        None,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                },
                            );
                        });

                        if recent_paths.is_empty() {
                            ui.add_space(8.0);
                            ui.label("Comics you open will appear here.");
                        } else {
                            ui.push_id("home_recent_grid", |ui| {
                                show_grid_rows_content(
                                    ui,
                                    recent_paths.len(),
                                    &layout,
                                    false,
                                    |ui, index, rect| {
                                        ui.push_id(index, |ui| {
                                            let path = PathBuf::from(&recent_paths[index]);
                                            if !is_missing_local_path(&path) {
                                                self.ensure_recent_cover(
                                                    &path,
                                                    ctx,
                                                    Arc::clone(&logger),
                                                );
                                            }
                                            let selected = focus == HomeFocus::Recent(index);
                                            if selected {
                                                ui.scroll_to_rect(rect, Some(egui::Align::Center));
                                            }
                                            if pointer_moved(ctx) && ui.rect_contains_pointer(rect)
                                            {
                                                focus = HomeFocus::Recent(index);
                                            }
                                            if self.draw_recent_grid_tile(
                                                ui,
                                                &path,
                                                ctx,
                                                rect,
                                                selected,
                                                config.appearance
                                                    == crate::config::Appearance::Oled,
                                                config.show_resume_page_on_thumbnails,
                                            ) {
                                                focus = HomeFocus::Recent(index);
                                                action = HomeAction::OpenRecent(path.clone());
                                            }
                                            draw_bookmark_toggle(
                                                ui,
                                                rect,
                                                &path,
                                                config,
                                                Arc::clone(&logger),
                                            );
                                        });
                                    },
                                );
                            });
                        }
                    }
                });
        });
        self.focus = focus;
        action
    }

    pub(crate) fn ensure_recent_cover(
        &self,
        path: &PathBuf,
        ctx: &egui::Context,
        logger: Arc<Mutex<UiLogger>>,
    ) {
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
        let generation = Arc::clone(&self.cover_generation);
        let request_generation = generation.load(Ordering::Relaxed);
        let ctx = ctx.clone();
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
                            rgba: image.into_raw().into(),
                        },
                        cached.warning,
                    ))
                })
                .await
                .map_err(|error| format!("Cover image worker failed: {error}"))?
            }
            .await;

            if generation.load(Ordering::Relaxed) != request_generation {
                return;
            }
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

    pub(crate) fn draw_recent_grid_tile(
        &mut self,
        ui: &mut egui::Ui,
        path: &PathBuf,
        ctx: &egui::Context,
        rect: egui::Rect,
        selected: bool,
        oled: bool,
        show_resume_page: bool,
    ) -> bool {
        let missing = is_missing_local_path(path);
        let cover = if missing {
            RecentCover::Missing
        } else {
            self.recent_cover_for(path, ctx)
        };
        let hover_text = match &cover {
            RecentCover::Missing => format!("File not found: {}", path.display()),
            RecentCover::Failed(error) => format!("Cover unavailable: {error}"),
            _ => format!("Open {}", path.display()),
        };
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
                        texture.resolution()[0] as f32,
                        texture.resolution()[1] as f32,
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
            RecentCover::Missing => {
                ui.painter().text(
                    egui::pos2(image_area.center().x, image_area.center().y - 10.0),
                    egui::Align2::CENTER_CENTER,
                    "!",
                    egui::FontId::proportional(42.0),
                    ui.visuals().error_fg_color,
                );
                ui.painter().text(
                    egui::pos2(image_area.center().x, image_area.center().y + 22.0),
                    egui::Align2::CENTER_CENTER,
                    "File not found",
                    egui::FontId::proportional(12.0),
                    ui.visuals().error_fg_color,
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

        if show_resume_page
            && !missing
            && let Ok(Some(page)) = crate::cache::resume_cache::load(path)
        {
            let badge_rect = egui::Rect::from_min_size(
                image_area.right_bottom() - egui::vec2(34.0, 26.0),
                egui::vec2(30.0, 22.0),
            );
            let (badge_fill, badge_text) = if oled {
                (egui::Color32::WHITE, egui::Color32::BLACK)
            } else {
                (egui::Color32::from_black_alpha(180), egui::Color32::WHITE)
            };
            ui.painter().rect_filled(badge_rect, 4.0, badge_fill);
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                (page + 1).to_string(),
                egui::FontId::proportional(13.0),
                badge_text,
            );
        }

        ui.interact(
            rect,
            ui.make_persistent_id(("recent_comic_grid_tile", path)),
            egui::Sense::click(),
        )
        .on_hover_text(hover_text)
        .clicked()
            && !missing
    }

    pub(crate) fn draw_folder_tile(
        &mut self,
        ui: &mut egui::Ui,
        path: &PathBuf,
        rect: egui::Rect,
        selected: bool,
    ) -> bool {
        let fill = if selected {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.noninteractive.bg_fill
        };
        let outline = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        };
        ui.painter().rect_filled(rect, 5.0, fill);
        ui.painter().rect_stroke(
            rect,
            5.0,
            egui::Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, outline),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            egui::pos2(rect.center().x, rect.center().y - 8.0),
            egui::Align2::CENTER_CENTER,
            "\u{f07b}",
            egui::FontId::proportional((rect.width() * 0.38).clamp(36.0, 76.0)),
            ui.visuals().text_color(),
        );
        let title = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into(),
        );
        ui.painter().with_clip_rect(rect.shrink(6.0)).text(
            egui::pos2(rect.center().x, rect.max.y - 6.0),
            egui::Align2::CENTER_BOTTOM,
            title,
            egui::FontId::proportional(14.0),
            ui.visuals().text_color(),
        );
        ui.interact(
            rect,
            ui.make_persistent_id(("home_bookmark_folder", path)),
            egui::Sense::click(),
        )
        .on_hover_text(format!("Open folder {}", path.display()))
        .clicked()
    }

    pub(crate) fn clear_memory_cache(&mut self) {
        self.cover_generation.fetch_add(1, Ordering::Relaxed);
        self.recent_cover_images.lock().unwrap().clear();
        self.recent_cover_textures.clear();
        self.focus = HomeFocus::BrowseFolders;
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

fn pointer_moved(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO)
}

fn is_missing_local_path(path: &Path) -> bool {
    let path = path.to_string_lossy();
    !path.starts_with("http://")
        && !path.starts_with("https://")
        && !Path::new(path.as_ref()).exists()
}

fn move_home_focus(
    focus: HomeFocus,
    bookmark_count: usize,
    recent_count: usize,
    columns: usize,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
) -> HomeFocus {
    let columns = columns.max(1);
    match focus {
        HomeFocus::BrowseFolders if right => HomeFocus::OpenComic,
        HomeFocus::OpenComic if left => HomeFocus::BrowseFolders,
        HomeFocus::OpenComic if right => HomeFocus::OpenFolder,
        HomeFocus::OpenFolder if left => HomeFocus::OpenComic,
        HomeFocus::BrowseFolders | HomeFocus::OpenComic | HomeFocus::OpenFolder if down => {
            if bookmark_count > 0 {
                HomeFocus::Bookmark(0)
            } else if recent_count > 0 {
                HomeFocus::Recent(0)
            } else {
                focus
            }
        }
        HomeFocus::Bookmark(index) => {
            let next =
                move_grid_selection(index, bookmark_count, columns, left, right, up, down, false);
            if down && next == index && recent_count > 0 {
                HomeFocus::Recent(index % columns.min(recent_count))
            } else if up && next == index {
                HomeFocus::BrowseFolders
            } else {
                HomeFocus::Bookmark(next)
            }
        }
        HomeFocus::Recent(index) => {
            let next =
                move_grid_selection(index, recent_count, columns, left, right, up, down, false);
            if up && next == index {
                if bookmark_count > 0 {
                    let last_row = (bookmark_count - 1) / columns * columns;
                    HomeFocus::Bookmark((last_row + index % columns).min(bookmark_count - 1))
                } else {
                    HomeFocus::BrowseFolders
                }
            } else {
                HomeFocus::Recent(next)
            }
        }
        _ => focus,
    }
}

#[cfg(test)]
mod tests {
    use super::{HomeFocus, move_home_focus};

    #[test]
    fn home_keyboard_moves_between_actions_bookmarks_and_recent_comics() {
        assert_eq!(
            move_home_focus(HomeFocus::BrowseFolders, 2, 2, 4, false, true, false, false),
            HomeFocus::OpenComic
        );
        assert_eq!(
            move_home_focus(HomeFocus::OpenComic, 2, 2, 4, false, true, false, false),
            HomeFocus::OpenFolder
        );
        assert_eq!(
            move_home_focus(HomeFocus::OpenFolder, 2, 2, 4, false, false, false, true),
            HomeFocus::Bookmark(0)
        );
        assert_eq!(
            move_home_focus(HomeFocus::BrowseFolders, 2, 2, 4, false, false, false, true),
            HomeFocus::Bookmark(0)
        );
        assert_eq!(
            move_home_focus(HomeFocus::Bookmark(1), 2, 2, 4, false, false, false, true),
            HomeFocus::Recent(1)
        );
    }
}

pub(crate) fn draw_bookmark_toggle(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    path: &Path,
    config: &mut AppConfig,
    logger: Arc<Mutex<UiLogger>>,
) {
    let is_bookmarked = config
        .bookmarks
        .iter()
        .any(|bookmark| bookmark == path.to_string_lossy().as_ref());
    let star_rect = egui::Rect::from_min_size(
        rect.right_top() + egui::vec2(-34.0, 6.0),
        egui::vec2(28.0, 28.0),
    );
    let button = egui::Button::new(if is_bookmarked { "★" } else { "☆" })
        .fill(ui.visuals().widgets.inactive.bg_fill);
    if ui
        .put(star_rect, button)
        .on_hover_text(if is_bookmarked {
            "Remove bookmark"
        } else {
            "Add bookmark"
        })
        .clicked()
    {
        toggle_bookmark(config, path, logger);
    }
}

pub(crate) fn toggle_bookmark(config: &mut AppConfig, path: &Path, logger: Arc<Mutex<UiLogger>>) {
    let previous = config.bookmarks.clone();
    config.toggle_bookmark(path);
    if let Err(error) = config.save() {
        config.bookmarks = previous;
        if let Ok(mut logger) = logger.lock() {
            logger.error(format!("Could not save bookmark: {error}"), None);
        }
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

fn open_tile(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let response = ui.add_sized(
        egui::vec2(width, 104.0),
        egui::Button::new(egui::RichText::new(icon).font(egui::FontId::proportional(46.0)))
            .selected(selected),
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
