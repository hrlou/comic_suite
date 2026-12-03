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
    pub(crate) right_to_left: bool,
    pub(crate) dual_page_mode: bool,
    pub(crate) spread_mode: SpreadMode,
    pub(crate) aligned_spreads: CustomSpreadLayout,
    pub(crate) custom_spreads: CustomSpreadLayout,
}

/// Caches and concurrency limits owned by the thumbnail grid.
pub(crate) struct ThumbnailMode {
    pub(crate) thumbnail_cache: Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    pub(crate) thumb_semaphore: Arc<tokio::sync::Semaphore>,
    thumbnail_failures: Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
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
            thumbnail_failures: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
    }

    pub(crate) fn clear_cache(&mut self) {
        self.thumbnail_cache = Arc::new(Mutex::new(std::collections::HashMap::new()));
        self.thumbnail_failures = Arc::new(Mutex::new(std::collections::HashMap::new()));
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
        root_ui: &mut egui::Ui,
        current_page: usize,
        total_pages: usize,
        source: ThumbnailSource,
    ) -> (usize, ModeAction) {
        let ctx = root_ui.ctx().clone();
        let ctx = &ctx;
        let archive_id = source
            .archive
            .as_ref()
            .map_or(0, |archive| Arc::as_ptr(archive) as usize);
        let textures = grid_texture_cache(ctx, archive_id);
        let spread_layout = match source.spread_mode {
            SpreadMode::Aligned => &source.aligned_spreads,
            SpreadMode::Custom => &source.custom_spreads,
        };
        let item_count = if source.dual_page_mode {
            spread_layout.spread_count()
        } else {
            total_pages
        };
        let mut selected_item = if source.dual_page_mode {
            spread_layout.spread_index(current_page)
        } else {
            current_page
        };
        let mut action = ModeAction::None;

        egui::CentralPanel::default().show(root_ui, |ui| {
            let (zoom, zoom_changed) = update_grid_zoom(ctx);
            let layout = GridLayout::new(scrollable_grid_width(ui), zoom);
            let (should_scroll_to_selection, input_action) = handle_thumbnail_grid_input(
                ctx,
                &mut selected_item,
                item_count,
                layout.columns,
                source.right_to_left,
            );
            action = map_thumbnail_action(
                input_action,
                total_pages,
                source.dual_page_mode,
                spread_layout,
            );
            let pointer_moved = ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
            let previous_anchor = ctx.data(|data| {
                data.get_temp::<GridScrollAnchor>(egui::Id::unique(GRID_SCROLL_ANCHOR_ID))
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
                        spread_layout,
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
                        action = ModeAction::SelectPage(page_for_grid_item(
                            selected_item,
                            total_pages,
                            source.dual_page_mode,
                            spread_layout,
                        ));
                    }
                },
            );
            let anchor = GridScrollAnchor {
                page_idx: selected_item,
                top_in_viewport: (selected_item / layout.columns) as f32 * row_height
                    - output.scroll_offset,
            };
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::unique(GRID_SCROLL_ANCHOR_ID), anchor);
            });
            let first_item = output.visible_rows.start.saturating_sub(2) * layout.columns;
            let last_item =
                ((output.visible_rows.end + 2).saturating_mul(layout.columns)).min(item_count);
            let first_page = if source.dual_page_mode {
                page_at_spread(first_item, spread_layout, total_pages)
            } else {
                first_item
            };
            let last_page = if last_item == 0 {
                0
            } else {
                let last_spread_page = if source.dual_page_mode {
                    page_at_spread(last_item.saturating_sub(1), spread_layout, total_pages)
                } else {
                    last_item - 1
                };
                if source.dual_page_mode {
                    paired_page(last_spread_page, total_pages, spread_layout)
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
            self.thumbnail_failures
                .lock()
                .unwrap()
                .retain(|page, _| (first_page..last_page).contains(page));
            textures
                .lock()
                .unwrap()
                .textures
                .retain(|page, _| (first_page..last_page).contains(page));
        });
        let current_page = page_for_grid_item(
            selected_item,
            total_pages,
            source.dual_page_mode,
            spread_layout,
        );
        (current_page.min(total_pages.saturating_sub(1)), action)
    }
}

fn map_thumbnail_action(
    action: ModeAction,
    total_pages: usize,
    dual_page_mode: bool,
    spread_layout: &CustomSpreadLayout,
) -> ModeAction {
    match action {
        ModeAction::SelectPage(item_idx) => ModeAction::SelectPage(page_for_grid_item(
            item_idx,
            total_pages,
            dual_page_mode,
            spread_layout,
        )),
        action => action,
    }
}

fn page_for_grid_item(
    item_idx: usize,
    total_pages: usize,
    dual_page_mode: bool,
    spread_layout: &CustomSpreadLayout,
) -> usize {
    if dual_page_mode {
        page_at_spread(item_idx, spread_layout, total_pages)
    } else {
        item_idx
    }
}

fn thumbnail_pages_for_item(
    item_idx: usize,
    total_pages: usize,
    dual_page_mode: bool,
    spread_layout: &CustomSpreadLayout,
) -> (usize, Option<usize>) {
    if !dual_page_mode {
        return (item_idx, None);
    }
    let first_page = page_at_spread(item_idx, spread_layout, total_pages);
    let second_page = paired_page(first_page, total_pages, spread_layout);

    (first_page, second_page)
}

fn page_at_spread(spread: usize, spread_layout: &CustomSpreadLayout, total_pages: usize) -> usize {
    spread_layout.page_at_spread(spread).min(total_pages)
}

fn paired_page(
    page: usize,
    total_pages: usize,
    spread_layout: &CustomSpreadLayout,
) -> Option<usize> {
    spread_layout
        .second_page(page)
        .filter(|next| *next < total_pages)
}

fn handle_thumbnail_grid_input(
    ctx: &egui::Context,
    current_page: &mut usize,
    total_pages: usize,
    columns: usize,
    right_to_left: bool,
) -> (bool, ModeAction) {
    use crate::controls::{ControlAction, pressed};
    if ctx.egui_wants_keyboard_input() {
        return (false, ModeAction::None);
    }
    let (left, right, up, down, enter, space, escape) = (
        pressed(ctx, ControlAction::Left),
        pressed(ctx, ControlAction::Right),
        pressed(ctx, ControlAction::Up),
        pressed(ctx, ControlAction::Down),
        pressed(ctx, ControlAction::Select),
        pressed(ctx, ControlAction::ToggleGrid),
        pressed(ctx, ControlAction::Back),
    );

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
        ThumbnailMode, handle_thumbnail_grid_input, map_thumbnail_action,
        pending_thumbnail_spinner_rect, thumbnail_pages_for_item,
    };
    use crate::modes::{CustomSpreadLayout, ModeAction, grid::grid_item_order};
    use crate::prelude::SpreadAlignment;

    #[test]
    fn clearing_thumbnails_isolates_in_flight_workers() {
        let mut mode = ThumbnailMode::new();
        let old_cache = mode.thumbnail_cache.clone();
        let old_failures = mode.thumbnail_failures.clone();
        mode.clear_cache();
        old_cache
            .lock()
            .unwrap()
            .insert(0, image::DynamicImage::new_rgba8(1, 1));
        old_failures
            .lock()
            .unwrap()
            .insert(0, std::time::Instant::now());
        assert!(mode.thumbnail_cache.lock().unwrap().is_empty());
        assert!(mode.thumbnail_failures.lock().unwrap().is_empty());
    }

    #[test]
    fn thumbnail_spreads_follow_selected_spread_alignment() {
        let pages1_and2 = CustomSpreadLayout::from_alignment(
            &[
                "1.jpg".into(),
                "2.jpg".into(),
                "3.jpg".into(),
                "4.jpg".into(),
                "5.jpg".into(),
            ],
            SpreadAlignment::Pages1And2,
        );
        let pages2_and3 = CustomSpreadLayout::from_alignment(
            &[
                "1.jpg".into(),
                "2.jpg".into(),
                "3.jpg".into(),
                "4.jpg".into(),
                "5.jpg".into(),
            ],
            SpreadAlignment::Pages2And3,
        );
        assert_eq!(
            thumbnail_pages_for_item(0, 5, true, &pages2_and3),
            (0, None)
        );
        assert_eq!(
            thumbnail_pages_for_item(1, 5, true, &pages2_and3),
            (1, Some(2))
        );
        assert_eq!(
            thumbnail_pages_for_item(2, 5, true, &pages2_and3),
            (3, Some(4))
        );
        assert_eq!(
            thumbnail_pages_for_item(0, 5, true, &pages1_and2),
            (0, Some(1))
        );
    }

    #[test]
    fn custom_thumbnails_follow_explicit_page_pairs() {
        let filenames = (1..=5)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let custom_spreads = CustomSpreadLayout::from_manifest(&filenames, &[[2, 3]]);

        assert_eq!(
            thumbnail_pages_for_item(0, 5, true, &custom_spreads),
            (0, None)
        );
        assert_eq!(
            thumbnail_pages_for_item(1, 5, true, &custom_spreads),
            (1, Some(2))
        );
        assert_eq!(
            thumbnail_pages_for_item(2, 5, true, &custom_spreads),
            (3, None)
        );
    }

    #[test]
    fn keyboard_selection_opens_the_first_page_of_a_custom_spread() {
        let filenames = (1..=5)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let spread_layout = CustomSpreadLayout::from_manifest(&filenames, &[[2, 3]]);
        let context = egui::Context::default();
        let mut selected_item = 2;
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        context.begin_pass(input);

        let (_, action) = handle_thumbnail_grid_input(&context, &mut selected_item, 4, 3, false);
        let action = map_thumbnail_action(action, 5, true, &spread_layout);

        assert_eq!(action, ModeAction::SelectPage(3));
        context.end_pass().drop_without_applying_deltas();
    }

    #[test]
    fn thumbnail_return_shortcut_keeps_its_default_and_custom_binding() {
        let context = egui::Context::default();
        let mut controls = crate::controls::Controls::default();
        let mut selected = 0;
        for (key, expected) in [
            (egui::Key::Space, ModeAction::ShowImage),
            (egui::Key::G, ModeAction::None),
        ] {
            crate::controls::set_context_controls(&context, &controls);
            context.begin_pass(egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            });
            assert_eq!(
                handle_thumbnail_grid_input(&context, &mut selected, 4, 3, false).1,
                expected
            );
            context.end_pass().drop_without_applying_deltas();
        }
        controls
            .assign(
                crate::controls::ControlAction::Editor,
                egui::Key::E,
                egui::Modifiers::NONE,
            )
            .unwrap();
        controls
            .assign(
                crate::controls::ControlAction::ToggleGrid,
                egui::Key::G,
                egui::Modifiers::NONE,
            )
            .unwrap();
        crate::controls::set_context_controls(&context, &controls);
        context.begin_pass(egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        });
        assert_eq!(
            handle_thumbnail_grid_input(&context, &mut selected, 4, 3, false).1,
            ModeAction::ShowImage
        );
        context.end_pass().drop_without_applying_deltas();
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
        context.end_pass().drop_without_applying_deltas();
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
        context.end_pass().drop_without_applying_deltas();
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
            ui.scope_id().with(("thumbnail", item_idx)),
            egui::Sense::click(),
        );
        if pointer_moved && response.hovered() {
            *current_item = item_idx;
        }

        if item_idx == *current_item {
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(3.0_f32, crate::config::selection_highlight_color(ui.ctx())),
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
                self.thumbnail_failures.clone(),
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
        } else if self
            .thumbnail_failures
            .lock()
            .unwrap()
            .contains_key(&page_idx)
        {
            ui.painter().with_clip_rect(rect).text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Preview unavailable",
                egui::FontId::proportional(12.0),
                ui.visuals().error_fg_color,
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
