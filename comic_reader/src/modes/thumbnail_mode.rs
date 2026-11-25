//! Virtualized thumbnail grid, selection, and asynchronous preview loading.

use crate::{
    modes::{
        CustomSpreadLayout, ModeAction,
        grid::{
            GRID_BORDER, GridLayout, move_grid_selection, row_scroll_offset, scrollable_grid_width,
            selection_scroll_offset, show_grid_rows, update_grid_zoom,
        },
    },
    prelude::*,
};
mod loading;
mod texture_cache;

use texture_cache::{GridTextureCache, get_thumbnail_texture, grid_texture_cache};

pub(crate) fn clear_grid_texture_cache(ctx: &egui::Context) {
    texture_cache::clear_grid_texture_cache(ctx);
}

/// Archive data needed by the grid without giving it ownership of app state.
pub(crate) struct ThumbnailSource {
    pub(crate) archive: Option<Arc<Mutex<ImageArchive>>>,
    pub(crate) filenames: Option<Arc<Vec<String>>>,
    pub(crate) image_lru: SharedImageCache,
    pub(crate) loading_pages: Arc<Mutex<HashSet<usize>>>,
    pub(crate) is_web_archive: bool,
    pub(crate) right_to_left: bool,
    pub(crate) dual_page_mode: bool,
    pub(crate) spread_mode: SpreadMode,
    pub(crate) spread_alignment: SpreadAlignment,
    pub(crate) custom_spreads: CustomSpreadLayout,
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
        current_page: usize,
        total_pages: usize,
        source: ThumbnailSource,
    ) -> (usize, ModeAction) {
        let archive_id = source
            .archive
            .as_ref()
            .map_or(0, |archive| Arc::as_ptr(archive) as usize);
        let textures = grid_texture_cache(ctx, archive_id);
        let item_count = if source.dual_page_mode {
            match source.spread_mode {
                SpreadMode::Aligned => source.spread_alignment.spread_count(total_pages),
                SpreadMode::Custom => source.custom_spreads.spread_count(),
            }
        } else {
            total_pages
        };
        let mut selected_item = if source.dual_page_mode {
            match source.spread_mode {
                SpreadMode::Aligned => source.spread_alignment.spread_index(current_page),
                SpreadMode::Custom => source.custom_spreads.spread_index(current_page),
            }
        } else {
            current_page
        };
        let mut action = ModeAction::None;

        egui::CentralPanel::default().show(ctx, |ui| {
            let (zoom, zoom_changed) = update_grid_zoom(ctx);
            let layout = GridLayout::new(scrollable_grid_width(ui), zoom);
            let (should_scroll_to_selection, input_action) = handle_thumbnail_grid_input(
                ctx,
                &mut selected_item,
                item_count,
                layout.columns,
                source.right_to_left,
            );
            if input_action != ModeAction::None {
                action = input_action;
            }
            let pointer_moved = ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
            let previous_anchor = ctx.data(|data| {
                data.get_temp::<GridScrollAnchor>(egui::Id::new(GRID_SCROLL_ANCHOR_ID))
            });
            let scroll_offset = if should_scroll_to_selection {
                Some(selection_scroll_offset(
                    selected_item,
                    &layout,
                    ui.available_height(),
                ))
            } else if zoom_changed {
                previous_anchor
                    .filter(|anchor| anchor.page_idx == selected_item)
                    .map(|anchor| {
                        row_scroll_offset(selected_item, &layout) - anchor.top_in_viewport
                    })
            } else {
                None
            };

            let output = show_grid_rows(
                ui,
                item_count,
                &layout,
                "thumbnail_grid",
                source.right_to_left,
                scroll_offset,
                |ui, page_idx, rect| {
                    let (first_page, second_page) = thumbnail_pages_for_item(
                        page_idx,
                        total_pages,
                        source.dual_page_mode,
                        source.spread_mode,
                        source.spread_alignment,
                        &source.custom_spreads,
                    );
                    if self.draw_thumbnail(
                        ui,
                        first_page,
                        second_page,
                        &mut selected_item,
                        page_idx,
                        rect,
                        layout.thumbnail_size,
                        pointer_moved,
                        &textures,
                        &source,
                    ) {
                        action = ModeAction::SelectPage(if source.dual_page_mode {
                            page_at_spread(
                                selected_item,
                                source.spread_mode,
                                source.spread_alignment,
                                &source.custom_spreads,
                                total_pages,
                            )
                        } else {
                            selected_item
                        });
                    }
                },
            );
            let anchor = GridScrollAnchor {
                page_idx: selected_item,
                top_in_viewport: (selected_item / layout.columns) as f32 * row_height
                    - output.scroll_offset,
            };
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new(GRID_SCROLL_ANCHOR_ID), anchor);
            });
            let first_item = output.visible_rows.start.saturating_sub(2) * layout.columns;
            let last_item =
                ((output.visible_rows.end + 2).saturating_mul(layout.columns)).min(item_count);
            let first_page = if source.dual_page_mode {
                page_at_spread(
                    first_item,
                    source.spread_mode,
                    source.spread_alignment,
                    &source.custom_spreads,
                    total_pages,
                )
            } else {
                first_item
            };
            let last_page = if last_item == 0 {
                0
            } else {
                let last_spread_page = if source.dual_page_mode {
                    page_at_spread(
                        last_item.saturating_sub(1),
                        source.spread_mode,
                        source.spread_alignment,
                        &source.custom_spreads,
                        total_pages,
                    )
                } else {
                    last_item - 1
                };
                if source.dual_page_mode {
                    paired_page(
                        last_spread_page,
                        total_pages,
                        source.spread_mode,
                        source.spread_alignment,
                        &source.custom_spreads,
                    )
                    .unwrap_or(last_spread_page)
                    .saturating_add(1)
                    .min(total_pages)
                } else {
                    last_spread_page.saturating_add(1).min(total_pages)
                }
            };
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
        let current_page = if source.dual_page_mode {
            page_at_spread(
                selected_item,
                source.spread_mode,
                source.spread_alignment,
                &source.custom_spreads,
                total_pages,
            )
        } else {
            selected_item
        };
        (current_page.min(total_pages.saturating_sub(1)), action)
    }
}

fn thumbnail_pages_for_item(
    item_idx: usize,
    total_pages: usize,
    dual_page_mode: bool,
    spread_mode: SpreadMode,
    spread_alignment: SpreadAlignment,
    custom_spreads: &CustomSpreadLayout,
) -> (usize, Option<usize>) {
    if !dual_page_mode {
        return (item_idx, None);
    }
    let first_page = page_at_spread(
        item_idx,
        spread_mode,
        spread_alignment,
        custom_spreads,
        total_pages,
    );
    let second_page = paired_page(
        first_page,
        total_pages,
        spread_mode,
        spread_alignment,
        custom_spreads,
    );

    (first_page, second_page)
}

fn page_at_spread(
    spread: usize,
    spread_mode: SpreadMode,
    spread_alignment: SpreadAlignment,
    custom_spreads: &CustomSpreadLayout,
    total_pages: usize,
) -> usize {
    match spread_mode {
        SpreadMode::Aligned => spread_alignment.page_at_spread(spread),
        SpreadMode::Custom => custom_spreads.page_at_spread(spread).min(total_pages),
    }
}

fn paired_page(
    page: usize,
    total_pages: usize,
    spread_mode: SpreadMode,
    spread_alignment: SpreadAlignment,
    custom_spreads: &CustomSpreadLayout,
) -> Option<usize> {
    match spread_mode {
        SpreadMode::Aligned => (spread_alignment.is_spread_start(page)
            && page.checked_add(1).is_some_and(|next| next < total_pages))
        .then(|| page + 1),
        SpreadMode::Custom => custom_spreads
            .second_page(page)
            .filter(|next| *next < total_pages),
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
    *current_page = move_grid_selection(
        *current_page,
        total_pages,
        columns,
        left,
        right,
        up,
        down,
        right_to_left,
    );

    (*current_page != previous_page, ModeAction::None)
}

#[cfg(test)]
mod tests {
    use super::{
        handle_thumbnail_grid_input, pending_thumbnail_spinner_rect, thumbnail_pages_for_item,
    };
    use crate::modes::{CustomSpreadLayout, ModeAction, grid::grid_item_order};
    use crate::prelude::{PageMetadata, SpreadAlignment, SpreadMode};

    #[test]
    fn thumbnail_spreads_follow_selected_spread_alignment() {
        assert_eq!(
            thumbnail_pages_for_item(
                0,
                5,
                true,
                SpreadMode::Aligned,
                SpreadAlignment::Pages2And3,
                &CustomSpreadLayout::default(),
            ),
            (0, None)
        );
        assert_eq!(
            thumbnail_pages_for_item(
                1,
                5,
                true,
                SpreadMode::Aligned,
                SpreadAlignment::Pages2And3,
                &CustomSpreadLayout::default(),
            ),
            (1, Some(2))
        );
        assert_eq!(
            thumbnail_pages_for_item(
                2,
                5,
                true,
                SpreadMode::Aligned,
                SpreadAlignment::Pages2And3,
                &CustomSpreadLayout::default(),
            ),
            (3, Some(4))
        );
        assert_eq!(
            thumbnail_pages_for_item(
                0,
                5,
                true,
                SpreadMode::Aligned,
                SpreadAlignment::Pages1And2,
                &CustomSpreadLayout::default(),
            ),
            (0, Some(1))
        );
    }

    #[test]
    fn custom_thumbnails_follow_explicit_page_pairs() {
        let filenames = (1..=5)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let custom_spreads = CustomSpreadLayout::from_manifest(
            &filenames,
            &[PageMetadata {
                filename: "2.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            }],
        );

        assert_eq!(
            thumbnail_pages_for_item(
                0,
                5,
                true,
                SpreadMode::Custom,
                SpreadAlignment::Pages2And3,
                &custom_spreads,
            ),
            (0, None)
        );
        assert_eq!(
            thumbnail_pages_for_item(
                1,
                5,
                true,
                SpreadMode::Custom,
                SpreadAlignment::Pages2And3,
                &custom_spreads,
            ),
            (1, Some(2))
        );
        assert_eq!(
            thumbnail_pages_for_item(
                2,
                5,
                true,
                SpreadMode::Custom,
                SpreadAlignment::Pages2And3,
                &custom_spreads,
            ),
            (3, None)
        );
    }

    #[test]
    fn stitched_thumbnail_shows_at_most_one_loading_spinner() {
        let spread = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 100.0));
        let page_rects = [
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0)),
            egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(200.0, 100.0)),
        ];

        assert_eq!(
            pending_thumbnail_spinner_rect(spread, page_rects, false, Some(false)),
            Some(spread)
        );
        assert_eq!(
            pending_thumbnail_spinner_rect(spread, page_rects, false, Some(true)),
            Some(page_rects[0])
        );
        assert_eq!(
            pending_thumbnail_spinner_rect(spread, page_rects, true, Some(false)),
            Some(page_rects[1])
        );
        assert_eq!(
            pending_thumbnail_spinner_rect(spread, page_rects, true, Some(true)),
            None
        );
        assert_eq!(
            pending_thumbnail_spinner_rect(spread, page_rects, false, None),
            Some(spread)
        );
    }

    #[test]
    fn right_to_left_thumbnail_rows_render_in_reverse_page_order() {
        assert_eq!(grid_item_order(0, 5, true), vec![4, 3, 2, 1, 0]);
        assert_eq!(grid_item_order(5, 10, true), vec![9, 8, 7, 6, 5]);
        assert_eq!(grid_item_order(0, 5, false), vec![0, 1, 2, 3, 4]);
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
        second_page_idx: Option<usize>,
        current_item: &mut usize,
        item_idx: usize,
        rect: egui::Rect,
        thumbnail_size: u32,
        pointer_moved: bool,
        textures: &Arc<Mutex<GridTextureCache>>,
        source: &ThumbnailSource,
    ) -> bool {
        let page_rects = if second_page_idx.is_some() {
            let middle = rect.center().x;
            let left_right = [
                egui::Rect::from_min_max(rect.min, egui::pos2(middle, rect.max.y)),
                egui::Rect::from_min_max(egui::pos2(middle, rect.min.y), rect.max),
            ];
            if source.right_to_left {
                [left_right[1], left_right[0]]
            } else {
                left_right
            }
        } else {
            [rect, egui::Rect::NOTHING]
        };
        let first_ready = self.draw_page_thumbnail(
            ui,
            page_idx,
            page_rects[0],
            thumbnail_size,
            textures,
            source,
        );
        let second_ready = second_page_idx.map(|second_page_idx| {
            self.draw_page_thumbnail(
                ui,
                second_page_idx,
                page_rects[1],
                thumbnail_size,
                textures,
                source,
            )
        });
        if let Some(spinner_rect) =
            pending_thumbnail_spinner_rect(rect, page_rects, first_ready, second_ready)
        {
            ui.put(spinner_rect, egui::Spinner::new());
        }

        let response = ui.interact(
            rect,
            ui.id().with(("thumbnail", item_idx)),
            egui::Sense::click(),
        );
        if pointer_moved && response.hovered() {
            *current_item = item_idx;
        }

        if item_idx == *current_item {
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(3.0_f32, egui::Color32::LIGHT_BLUE),
                egui::StrokeKind::Outside,
            );
        }
        draw_page_number(ui, rect, page_idx, second_page_idx);

        if response.clicked() {
            *current_item = item_idx;
            return true;
        }
        false
    }

    fn draw_page_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        page_idx: usize,
        rect: egui::Rect,
        thumbnail_size: u32,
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
            let image_rect = fit_image_in_rect(rect, texture.width as f32, texture.height as f32);
            ui.painter().image(
                texture.handle.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            true
        } else {
            false
        }
    }
}

fn pending_thumbnail_spinner_rect(
    spread_rect: egui::Rect,
    page_rects: [egui::Rect; 2],
    first_ready: bool,
    second_ready: Option<bool>,
) -> Option<egui::Rect> {
    match (first_ready, second_ready) {
        (false, Some(false)) => Some(spread_rect),
        (false, Some(true)) => Some(page_rects[0]),
        (true, Some(false)) => Some(page_rects[1]),
        (false, None) => Some(spread_rect),
        (true, _) => None,
    }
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

fn fit_image_in_rect(rect: egui::Rect, width: f32, height: f32) -> egui::Rect {
    let scale = (rect.width() / width).min(rect.height() / height);
    egui::Rect::from_center_size(rect.center(), egui::vec2(width * scale, height * scale))
}

fn draw_page_number(
    ui: &egui::Ui,
    rect: egui::Rect,
    page_idx: usize,
    second_page_idx: Option<usize>,
) {
    let text = second_page_idx.map_or_else(
        || (page_idx + 1).to_string(),
        |second| format!("{}-{}", page_idx + 1, second + 1),
    );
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
