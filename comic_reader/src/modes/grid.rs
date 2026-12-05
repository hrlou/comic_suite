//! Shared layout, row rendering, and navigation for reader grids.

use egui::{self, Ui};
use std::ops::Range;

pub(crate) const GRID_BORDER: f32 = 8.0;
const GRID_EDGE_MARGIN: f32 = 24.0;
const MIN_THUMBNAIL_SIZE: f32 = 140.0;
const MIN_GRID_ZOOM: f32 = 0.5;
const MAX_GRID_ZOOM: f32 = 3.0;
const GRID_ZOOM_STEP: f32 = 1.2;
const GRID_ZOOM_ID: &str = "thumbnail_grid_zoom";

pub(crate) struct GridLayout {
    pub(crate) columns: usize,
    pub(crate) thumbnail_size: u32,
}

impl GridLayout {
    pub(crate) fn new(available_width: f32, zoom: f32) -> Self {
        let min_thumbnail_size = MIN_THUMBNAIL_SIZE * zoom;
        let columns = ((available_width - 2.0 * GRID_EDGE_MARGIN - GRID_BORDER)
            / (min_thumbnail_size + GRID_BORDER))
            .floor()
            .max(1.0) as usize;
        let thumbnail_size =
            ((available_width - (columns as f32 + 1.0) * GRID_BORDER - 2.0 * GRID_EDGE_MARGIN)
                / columns as f32)
                .floor()
                .max(1.0) as u32;

        Self {
            columns,
            thumbnail_size,
        }
    }
}

pub(crate) fn scrollable_grid_width(ui: &Ui) -> f32 {
    let scroll = ui.spacing().scroll;
    (ui.available_width() - scroll.bar_width - scroll.bar_inner_margin - scroll.bar_outer_margin)
        .max(0.0)
}

pub(crate) fn update_grid_zoom(ctx: &egui::Context) -> (f32, bool) {
    let zoom_id = egui::Id::unique(GRID_ZOOM_ID);
    let current_zoom = ctx
        .data(|data| data.get_temp::<f32>(zoom_id))
        .unwrap_or(1.0);
    use crate::controls::{ControlAction, pressed};
    let (zoom_in, zoom_out) = if ctx.egui_wants_keyboard_input() {
        (false, false)
    } else {
        (
            pressed(ctx, ControlAction::ZoomIn),
            pressed(ctx, ControlAction::ZoomOut),
        )
    };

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

pub(crate) fn selection_scroll_offset(
    index: usize,
    layout: &GridLayout,
    viewport_height: f32,
) -> f32 {
    let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
    row_scroll_offset(index, layout) - (viewport_height - row_height) * 0.5
}

pub(crate) fn row_scroll_offset(index: usize, layout: &GridLayout) -> f32 {
    (index / layout.columns) as f32 * (layout.thumbnail_size as f32 + GRID_BORDER)
}

pub(crate) fn fit_thumbnail_rect(
    bounds: egui::Rect,
    width: f32,
    height: f32,
    max_size: f32,
) -> egui::Rect {
    let scale = (max_size / width).min(max_size / height);
    let size = egui::vec2(width * scale, height * scale);
    egui::Rect::from_center_size(bounds.center(), size)
}

pub(crate) struct GridRowsOutput {
    pub(crate) visible_rows: Range<usize>,
    pub(crate) scroll_offset: f32,
}

pub(crate) fn show_grid_rows(
    ui: &mut Ui,
    item_count: usize,
    layout: &GridLayout,
    id_salt: &'static str,
    right_to_left: bool,
    scroll_offset: Option<f32>,
    mut draw_item: impl FnMut(&mut Ui, usize, egui::Rect),
) -> GridRowsOutput {
    let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
    let row_height_without_spacing = row_height - ui.spacing().item_spacing.y;
    let row_count = item_count.div_ceil(layout.columns);
    ui.add_space(GRID_EDGE_MARGIN);
    let scroll_area = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false]);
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
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(GRID_EDGE_MARGIN);
                    let row_start = row * layout.columns;
                    let row_end = (row_start + layout.columns).min(item_count);
                    add_row_alignment_space(
                        ui,
                        layout.columns,
                        row_end - row_start,
                        layout.thumbnail_size as f32,
                        GRID_BORDER,
                        right_to_left,
                    );
                    for index in grid_item_order(row_start, row_end, right_to_left) {
                        let rect = ui
                            .allocate_space(egui::vec2(
                                layout.thumbnail_size as f32,
                                layout.thumbnail_size as f32,
                            ))
                            .1;
                        draw_item(ui, index, rect);
                        ui.add_space(GRID_BORDER);
                    }
                    ui.add_space(GRID_EDGE_MARGIN);
                });
            }
            visible_range
        },
    );

    GridRowsOutput {
        visible_rows: output.inner,
        scroll_offset: output.state.clamped_offset().y,
    }
}

pub(crate) fn show_grid_rows_content(
    ui: &mut Ui,
    item_count: usize,
    layout: &GridLayout,
    right_to_left: bool,
    mut draw_item: impl FnMut(&mut Ui, usize, egui::Rect),
) {
    let row_count = item_count.div_ceil(layout.columns);
    ui.add_space(GRID_EDGE_MARGIN);
    for row in 0..row_count {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(GRID_EDGE_MARGIN);
            let row_start = row * layout.columns;
            let row_end = (row_start + layout.columns).min(item_count);
            for index in grid_item_order(row_start, row_end, right_to_left) {
                let rect = ui
                    .allocate_space(egui::vec2(
                        layout.thumbnail_size as f32,
                        layout.thumbnail_size as f32,
                    ))
                    .1;
                draw_item(ui, index, rect);
                ui.add_space(GRID_BORDER);
            }
            ui.add_space(GRID_EDGE_MARGIN);
        });
        if row + 1 < row_count {
            ui.add_space(GRID_BORDER - ui.spacing().item_spacing.y);
        }
    }
}

pub(crate) fn grid_item_order(row_start: usize, row_end: usize, right_to_left: bool) -> Vec<usize> {
    if right_to_left {
        (row_start..row_end).rev().collect()
    } else {
        (row_start..row_end).collect()
    }
}

pub(crate) fn add_row_alignment_space(
    ui: &mut Ui,
    columns: usize,
    row_len: usize,
    item_width: f32,
    item_spacing: f32,
    right_to_left: bool,
) {
    if right_to_left && row_len < columns {
        ui.add_space((columns - row_len) as f32 * (item_width + item_spacing));
    }
}

pub(crate) fn move_grid_selection(
    selected: usize,
    count: usize,
    columns: usize,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    right_to_left: bool,
) -> usize {
    if count == 0 {
        return 0;
    }

    let selected = selected.min(count - 1);
    let columns = columns.max(1);
    let row = selected / columns;
    let row_start = row * columns;
    let row_len = (count - row_start).min(columns);
    let column_in_row = selected - row_start;
    let visual_column = if right_to_left {
        row_len - 1 - column_in_row
    } else {
        column_in_row
    };

    if left || right {
        let target_column = if left {
            visual_column.saturating_sub(1)
        } else {
            (visual_column + 1).min(row_len - 1)
        };
        if (left && visual_column == 0) || (right && visual_column + 1 == row_len) {
            return selected;
        }
        let target_index = if right_to_left {
            row_start + row_len - 1 - target_column
        } else {
            row_start + target_column
        };
        target_index
    } else if up || down {
        if (up && row == 0) || (down && row + 1 >= count.div_ceil(columns)) {
            return selected;
        }
        let target_row = if up { row - 1 } else { row + 1 };
        let target_start = target_row * columns;
        let target_len = (count - target_start).min(columns);
        if right_to_left {
            let column = visual_column + columns - row_len;
            let target_column = column.clamp(columns - target_len, columns - 1);
            target_start + columns - 1 - target_column
        } else {
            target_start + visual_column.min(target_len - 1)
        }
    } else {
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_grid_layout_keeps_at_least_one_column_for_narrow_viewports() {
        let layout = GridLayout::new(1.0, 1.0);
        assert_eq!(layout.columns, 1);
        assert!(layout.thumbnail_size >= 1);
    }

    #[test]
    fn shared_grid_layout_fits_four_default_items_at_standard_width() {
        let layout = GridLayout::new(720.0, 1.0);
        assert_eq!(layout.columns, 4);
        assert_eq!(layout.thumbnail_size, 158);
    }

    #[test]
    fn scrollable_grid_layout_fits_inside_viewport_after_scrollbar_reservation() {
        let viewport_width = 1000.0;
        let scrollbar_width = 18.0;
        let layout = GridLayout::new(viewport_width - scrollbar_width, 1.0);
        let row_width = layout.columns as f32 * layout.thumbnail_size as f32
            + layout.columns as f32 * GRID_BORDER
            + 2.0 * GRID_EDGE_MARGIN;

        assert!(row_width <= viewport_width - scrollbar_width);
    }

    #[test]
    fn shared_grid_rows_and_navigation_support_rtl_when_requested() {
        assert_eq!(grid_item_order(0, 5, true), vec![4, 3, 2, 1, 0]);
        assert_eq!(
            move_grid_selection(0, 10, 5, true, false, false, false, true),
            1
        );
        assert_eq!(
            move_grid_selection(0, 10, 5, true, false, false, false, false),
            0
        );
    }

    #[test]
    fn horizontal_navigation_follows_visual_cells_without_wrapping_rows() {
        assert_eq!(
            move_grid_selection(4, 10, 5, false, true, false, false, false),
            4
        );
        assert_eq!(
            move_grid_selection(5, 10, 5, true, false, false, false, false),
            5
        );
        assert_eq!(
            move_grid_selection(4, 10, 5, true, false, false, false, true),
            4
        );
        assert_eq!(
            move_grid_selection(4, 10, 5, false, true, false, false, true),
            3
        );
    }

    #[test]
    fn vertical_navigation_preserves_visual_column_in_partial_rtl_rows() {
        assert_eq!(
            move_grid_selection(6, 7, 5, false, false, true, false, true),
            1
        );
        assert_eq!(
            move_grid_selection(4, 7, 5, false, false, false, true, true),
            6
        );
        assert_eq!(
            move_grid_selection(0, 7, 5, false, false, false, true, true),
            5
        );
        assert_eq!(
            move_grid_selection(5, 7, 5, false, false, true, false, true),
            0
        );
    }

    #[test]
    fn right_to_left_partial_thumbnail_row_aligns_with_rightmost_columns() {
        let ctx = egui::Context::default();
        let layout = GridLayout {
            columns: 5,
            thumbnail_size: 100,
        };
        let mut rects = [egui::Rect::NOTHING; 7];
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700.0, 500.0),
                )),
                ..Default::default()
            },
            |ui| {
                show_grid_rows(
                    ui,
                    7,
                    &layout,
                    "alignment_test",
                    true,
                    None,
                    |_, index, rect| {
                        rects[index] = rect;
                    },
                );
            },
        )
        .drop_without_applying_deltas();
        assert_eq!(rects[5].left(), rects[0].left());
        assert_eq!(rects[6].left(), rects[1].left());
    }

    #[test]
    fn editor_card_rows_align_partial_rtl_rows_without_shifting_ltr() {
        for right_to_left in [false, true] {
            let ctx = egui::Context::default();
            let mut rows = [[egui::Rect::NOTHING; 5]; 2];
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 500.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    for (row, len) in [5, 2].into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            add_row_alignment_space(ui, 5, len, 142.0, 8.0, right_to_left);
                            for rect in rows[row].iter_mut().take(len) {
                                *rect = ui.allocate_space(egui::vec2(142.0, 190.0)).1;
                                let mut card_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink(8.0))
                                        .layout(egui::Layout::top_down(egui::Align::Center)),
                                );
                                card_ui.vertical_centered(|ui| {
                                    ui.allocate_space(egui::vec2(100.0, 120.0));
                                    ui.label("Page 001");
                                    ui.label("page.jpg");
                                });
                            }
                        });
                    }
                },
            )
            .drop_without_applying_deltas();
            let offset = if right_to_left { 3 } else { 0 };
            assert_eq!(rows[1][0].left(), rows[0][offset].left());
            assert_eq!(rows[1][1].left(), rows[0][offset + 1].left());
        }
    }

    #[test]
    fn thumbnail_fitting_preserves_aspect_ratio_and_centers() {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 200.0));
        let fitted = fit_thumbnail_rect(bounds, 400.0, 200.0, 100.0);
        assert_eq!(fitted.size(), egui::vec2(100.0, 50.0));
        assert_eq!(fitted.center(), bounds.center());
    }
}
