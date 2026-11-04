//! Virtualized thumbnail grid, selection, and asynchronous preview loading.

use crate::{modes::ModeAction, prelude::*};
mod layout;
mod loading;
mod texture_cache;

use layout::{GRID_BORDER, GridLayout, fit_thumbnail_rect};
use texture_cache::{GridTextureCache, get_thumbnail_texture, grid_texture_cache};

/// Archive data needed by the grid without giving it ownership of app state.
pub(crate) struct ThumbnailSource {
    pub(crate) archive: Option<Arc<Mutex<ImageArchive>>>,
    pub(crate) filenames: Option<Arc<Vec<String>>>,
    pub(crate) image_lru: SharedImageCache,
    pub(crate) loading_pages: Arc<Mutex<HashSet<usize>>>,
    pub(crate) is_web_archive: bool,
    pub(crate) right_to_left: bool,
}

/// Caches and concurrency limits owned by the thumbnail grid.
pub(crate) struct ThumbnailMode {
    pub(crate) thumbnail_cache: Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    pub(crate) thumb_semaphore: Arc<tokio::sync::Semaphore>,
}

impl Default for ThumbnailMode {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbnailMode {
    pub(crate) fn new() -> Self {
        Self {
            thumbnail_cache: Arc::new(Mutex::new(std::collections::HashMap::new())),
            thumb_semaphore: Arc::new(tokio::sync::Semaphore::new(8)),
        }
    }
}

const GRID_EDGE_MARGIN: f32 = 24.0;
const MIN_GRID_ZOOM: f32 = 0.5;
const MAX_GRID_ZOOM: f32 = 3.0;
const GRID_ZOOM_STEP: f32 = 1.2;
const GRID_ZOOM_ID: &str = "thumbnail_grid_zoom";
const GRID_SCROLL_ANCHOR_ID: &str = "thumbnail_grid_scroll_anchor";

#[derive(Clone, Copy)]
struct GridScrollAnchor {
    page_idx: usize,
    top_in_viewport: f32,
}

impl ThumbnailMode {
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        mut current_page: usize,
        total_pages: usize,
        source: ThumbnailSource,
    ) -> (usize, ModeAction) {
        let archive_id = source
            .archive
            .as_ref()
            .map_or(0, |archive| Arc::as_ptr(archive) as usize);
        let textures = grid_texture_cache(ctx, archive_id);
        let mut action = ModeAction::None;

        egui::CentralPanel::default().show(ctx, |ui| {
            let (zoom, zoom_changed) = update_grid_zoom(ctx);
            let layout = GridLayout::new(ui.available_width(), zoom);
            let (should_scroll_to_selection, input_action) = handle_thumbnail_grid_input(
                ctx,
                &mut current_page,
                total_pages,
                layout.columns,
                source.right_to_left,
            );
            if input_action != ModeAction::None {
                action = input_action;
            }
            let pointer_moved = ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
            let row_height_without_spacing = row_height - ui.spacing().item_spacing.y;
            let row_count = total_pages.div_ceil(layout.columns);
            let previous_anchor = ctx.data(|data| {
                data.get_temp::<GridScrollAnchor>(egui::Id::new(GRID_SCROLL_ANCHOR_ID))
            });
            let scroll_offset = if should_scroll_to_selection {
                Some(
                    (current_page / layout.columns) as f32 * row_height
                        - (ui.available_height() - row_height) * 0.5,
                )
            } else if zoom_changed {
                previous_anchor
                    .filter(|anchor| anchor.page_idx == current_page)
                    .map(|anchor| {
                        (current_page / layout.columns) as f32 * row_height - anchor.top_in_viewport
                    })
            } else {
                None
            };

            ui.add_space(GRID_EDGE_MARGIN);
            let scroll_area = egui::ScrollArea::vertical().id_salt("thumbnail_grid");
            let scroll_area = if let Some(offset) = scroll_offset {
                scroll_area.vertical_scroll_offset(offset.max(0.0))
            } else {
                scroll_area
            };
            let output = scroll_area.show_rows(
                ui,
                row_height_without_spacing,
                row_count,
                |ui, visible_rows| {
                    let visible_range = visible_rows.clone();
                    for row in visible_rows {
                        ui.horizontal(|ui| {
                            ui.add_space(GRID_EDGE_MARGIN);
                            let row_start = row * layout.columns;
                            let row_end = (row_start + layout.columns).min(total_pages);
                            let row_pages =
                                row_page_order(row_start, row_end, source.right_to_left);

                            for page_idx in row_pages {
                                let rect = ui.allocate_space(egui::vec2(
                                    layout.thumbnail_size as f32,
                                    layout.thumbnail_size as f32,
                                ));
                                if self.draw_thumbnail(
                                    ui,
                                    page_idx,
                                    &mut current_page,
                                    rect.1,
                                    layout.thumbnail_size,
                                    pointer_moved,
                                    &textures,
                                    &source,
                                ) {
                                    action = ModeAction::SelectPage(current_page);
                                }
                                ui.add_space(GRID_BORDER);
                            }

                            ui.add_space(GRID_EDGE_MARGIN);
                        });
                    }
                    visible_range
                },
            );
            let anchor = GridScrollAnchor {
                page_idx: current_page,
                top_in_viewport: (current_page / layout.columns) as f32 * row_height
                    - output.state.offset.y,
            };
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new(GRID_SCROLL_ANCHOR_ID), anchor);
            });
            let first_page = output.inner.start.saturating_sub(2) * layout.columns;
            let last_page = (output.inner.end + 2)
                .saturating_mul(layout.columns)
                .min(total_pages);
            self.thumbnail_cache
                .lock()
                .unwrap()
                .retain(|page, _| (first_page..last_page).contains(page));
            textures
                .lock()
                .unwrap()
                .textures
                .retain(|page, _| (first_page..last_page).contains(page));
        });
        (current_page, action)
    }
}

fn row_page_order(row_start: usize, row_end: usize, right_to_left: bool) -> Vec<usize> {
    if right_to_left {
        (row_start..row_end).rev().collect()
    } else {
        (row_start..row_end).collect()
    }
}

fn handle_thumbnail_grid_input(
    ctx: &egui::Context,
    current_page: &mut usize,
    total_pages: usize,
    columns: usize,
    right_to_left: bool,
) -> (bool, ModeAction) {
    let (left, right, up, down, enter, space, escape) = ctx.input(|input| {
        (
            input.key_pressed(egui::Key::ArrowLeft),
            input.key_pressed(egui::Key::ArrowRight),
            input.key_pressed(egui::Key::ArrowUp),
            input.key_pressed(egui::Key::ArrowDown),
            input.key_pressed(egui::Key::Enter),
            input.key_pressed(egui::Key::Space),
            input.key_pressed(egui::Key::Escape),
        )
    });

    if escape {
        return (false, ModeAction::ShowFolderBrowser);
    }
    if space {
        return (false, ModeAction::ShowImage);
    }
    if enter {
        return (false, ModeAction::SelectPage(*current_page));
    }

    let previous_page = *current_page;
    let (previous_key, next_key) = if right_to_left {
        (right, left)
    } else {
        (left, right)
    };

    if previous_key || up {
        let step = if up { columns } else { 1 };
        *current_page = current_page.saturating_sub(step);
    } else if next_key || down {
        let step = if down { columns } else { 1 };
        *current_page = current_page
            .saturating_add(step)
            .min(total_pages.saturating_sub(1));
    }

    (*current_page != previous_page, ModeAction::None)
}

#[cfg(test)]
mod tests {
    use super::{handle_thumbnail_grid_input, row_page_order};
    use crate::modes::ModeAction;

    #[test]
    fn right_to_left_thumbnail_rows_render_in_reverse_page_order() {
        assert_eq!(row_page_order(0, 5, true), vec![4, 3, 2, 1, 0]);
        assert_eq!(row_page_order(5, 10, true), vec![9, 8, 7, 6, 5]);
        assert_eq!(row_page_order(0, 5, false), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn left_arrow_advances_page_in_right_to_left_thumbnail_grid() {
        let context = egui::Context::default();
        let mut current_page = 0;
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        context.begin_pass(input);

        let (_, action) = handle_thumbnail_grid_input(&context, &mut current_page, 10, 5, true);

        assert_eq!(current_page, 1);
        assert_eq!(action, ModeAction::None);
        let _ = context.end_pass();
    }

    #[test]
    fn escape_from_thumbnail_grid_returns_to_folder_browser() {
        let context = egui::Context::default();
        let mut current_page = 0;
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        context.begin_pass(input);

        let (_, action) = handle_thumbnail_grid_input(&context, &mut current_page, 10, 5, false);

        assert_eq!(action, ModeAction::ShowFolderBrowser);
        let _ = context.end_pass();
    }
}

impl ThumbnailMode {
    fn draw_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        page_idx: usize,
        current_page: &mut usize,
        rect: egui::Rect,
        thumbnail_size: u32,
        pointer_moved: bool,
        textures: &Arc<Mutex<GridTextureCache>>,
        source: &ThumbnailSource,
    ) -> bool {
        if ui.is_rect_visible(rect) {
            loading::ensure_thumbnail_loaded(
                self.thumbnail_cache.clone(),
                self.thumb_semaphore.clone(),
                page_idx,
                thumbnail_size,
                ui.ctx().clone(),
                source,
            );
        }

        if let Some(texture) =
            get_thumbnail_texture(ui.ctx(), textures, &self.thumbnail_cache, page_idx)
        {
            let image_rect = fit_thumbnail_rect(
                rect,
                texture.width as f32,
                texture.height as f32,
                thumbnail_size as f32,
            );
            ui.painter().image(
                texture.handle.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            ui.put(rect, egui::Spinner::new());
        }

        let response = ui.interact(
            rect,
            ui.id().with(("thumbnail", page_idx)),
            egui::Sense::click(),
        );
        if pointer_moved && response.hovered() {
            *current_page = page_idx;
        }

        if page_idx == *current_page {
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(3.0_f32, egui::Color32::LIGHT_BLUE),
                egui::StrokeKind::Outside,
            );
        }
        draw_page_number(ui, rect, page_idx);

        if response.clicked() {
            *current_page = page_idx;
            return true;
        }
        false
    }
}

fn update_grid_zoom(ctx: &egui::Context) -> (f32, bool) {
    let zoom_id = egui::Id::new(GRID_ZOOM_ID);
    let current_zoom = ctx
        .data(|data| data.get_temp::<f32>(zoom_id))
        .unwrap_or(1.0);
    let (zoom_in, zoom_out) = ctx.input(|input| {
        (
            input.key_pressed(egui::Key::Equals) || input.key_pressed(egui::Key::Plus),
            input.key_pressed(egui::Key::Minus),
        )
    });

    let zoom = if zoom_in {
        (current_zoom * GRID_ZOOM_STEP).min(MAX_GRID_ZOOM)
    } else if zoom_out {
        (current_zoom / GRID_ZOOM_STEP).max(MIN_GRID_ZOOM)
    } else {
        current_zoom.clamp(MIN_GRID_ZOOM, MAX_GRID_ZOOM)
    };
    let changed = (zoom - current_zoom).abs() > f32::EPSILON;
    ctx.data_mut(|data| data.insert_temp(zoom_id, zoom));
    (zoom, changed)
}

fn decode_thumbnail_image(data: &[u8]) -> Option<image::DynamicImage> {
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        use image::AnimationDecoder;
        use image::codecs::gif::GifDecoder;
        use std::io::Cursor;

        let decoder = GifDecoder::new(Cursor::new(data)).ok()?;
        let first_frame = decoder.into_frames().next()?.ok()?;
        Some(image::DynamicImage::from(first_frame.into_buffer()))
    } else {
        image::load_from_memory(data).ok()
    }
}

fn draw_page_number(ui: &egui::Ui, rect: egui::Rect, page_idx: usize) {
    let text = (page_idx + 1).to_string();
    let text_pos = rect.right_bottom() - egui::vec2(6.0, 6.0);
    let galley = ui.painter().layout_no_wrap(
        text.clone(),
        egui::FontId::proportional(14.0),
        egui::Color32::WHITE,
    );
    let background = egui::Rect::from_min_size(
        text_pos - egui::vec2(galley.size().x, galley.size().y),
        galley.size(),
    );
    ui.painter()
        .rect_filled(background, 2.0, egui::Color32::from_black_alpha(160));
    ui.painter().text(
        text_pos,
        egui::Align2::RIGHT_BOTTOM,
        text,
        egui::FontId::proportional(14.0),
        egui::Color32::WHITE,
    );
}
