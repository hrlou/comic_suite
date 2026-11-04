//! Single- and double-page presentation, zoom/pan state, and image-area input.

use crate::{cache::SharedImageCache, modes::ModeAction, prelude::*};

/// State local to the image-reading mode.
pub(crate) struct ImageViewMode {
    pub(crate) texture_cache: TextureCache,
    pub(crate) zoom: f32,
    pub(crate) pan_offset: Vec2,
    pub(crate) original_pan_offset: Vec2,
    pub(crate) drag_start: Option<egui::Pos2>,
    pub(crate) double_page_mode: bool,
    pub(crate) right_to_left: bool,
    pub(crate) has_initialised_zoom: bool,
}

impl ImageViewMode {
    pub(crate) fn new() -> Self {
        Self {
            texture_cache: TextureCache::new(),
            zoom: 1.0,
            pan_offset: Vec2::ZERO,
            original_pan_offset: Vec2::ZERO,
            drag_start: None,
            double_page_mode: DEFAULT_DUAL_PAGE_MODE,
            right_to_left: DEFAULT_RIGHT_TO_LEFT,
            has_initialised_zoom: false,
        }
    }

    pub(crate) fn reset_zoom(&mut self, area: Rect, loaded: &LoadedPage) {
        let (w, h) = loaded.image.dimensions();
        let avail = area.size();
        let scale_x = avail.x / w as f32;
        let scale_y = avail.y / h as f32;
        self.zoom = scale_x.min(scale_y).min(1.0);
        self.pan_offset = Vec2::ZERO;
        self.has_initialised_zoom = true;
    }

    pub(crate) fn on_page_changed(&mut self) {
        self.has_initialised_zoom = false;
        self.texture_cache.clear();
        self.pan_offset = Vec2::ZERO;
    }
}

impl ImageViewMode {
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        image_lru: SharedImageCache,
        current_page: usize,
        total_pages: usize,
    ) -> ModeAction {
        if total_pages == 0 {
            return ModeAction::None;
        }

        let response = self.display_central_image_area(ctx, image_lru, current_page, total_pages);

        if response.hovered()
            && let Some(cursor_pos) = ctx.input(|i| i.pointer.hover_pos())
        {
            let _zoomed = handle_zoom(
                &mut self.zoom,
                &mut self.pan_offset,
                cursor_pos,
                response.rect,
                ctx.input(|i| i.raw_scroll_delta.y),
                0.05,
                10.0,
                &mut self.texture_cache,
                &mut self.has_initialised_zoom,
            );
        }

        let right_to_left = self.right_to_left;
        ctx.input(|input| {
            let left = input.key_pressed(egui::Key::ArrowLeft);
            let right = input.key_pressed(egui::Key::ArrowRight);
            if let Some(action) = horizontal_page_action(left, right, right_to_left) {
                action
            } else if input.key_pressed(egui::Key::Space) || input.key_pressed(egui::Key::Escape) {
                ModeAction::ShowThumbnails
            } else {
                ModeAction::None
            }
        })
    }

    fn display_central_image_area(
        &mut self,
        ctx: &Context,
        image_lru: SharedImageCache,
        current_page: usize,
        total_pages: usize,
    ) -> egui::Response {
        let mut response_opt = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            let image_area = ui.available_rect_before_wrap();

            let response = ui.allocate_rect(image_area, egui::Sense::click_and_drag());
            response_opt = Some(response.clone());

            let (loaded1, loaded2, single_loaded) = {
                let mut image_lru = image_lru.lock().unwrap();
                let page2 = if current_page + 1 < total_pages {
                    current_page + 1
                } else {
                    usize::MAX
                };

                (
                    image_lru.get(&current_page).cloned(),
                    if page2 != usize::MAX {
                        image_lru.get(&page2).cloned()
                    } else {
                        None
                    },
                    image_lru.get(&current_page).cloned(),
                )
            };

            let should_pair = self.double_page_mode
                && matches!(
                    (&loaded1, &loaded2),
                    (Some(first), Some(second)) if same_resolution(first, second)
                );
            let total_size = if should_pair {
                if let (Some(l1), Some(l2)) = (&loaded1, &loaded2) {
                    let (w1, h1) = l1.image.dimensions();
                    let (w2, h2) = l2.image.dimensions();
                    (w1 + w2, h1.max(h2))
                } else if let Some(l1) = &loaded1 {
                    l1.image.dimensions()
                } else {
                    (0, 0)
                }
            } else if let Some(ref l) = single_loaded {
                l.image.dimensions()
            } else {
                (0, 0)
            };

            handle_pan(
                &mut self.pan_offset,
                &mut self.drag_start,
                &mut self.original_pan_offset,
                &response,
            );

            if response.drag_stopped() {
                clamp_pan(self, total_size, image_area);
            }

            if self.double_page_mode {
                if should_pair && let (Some(l1), Some(l2)) = (&loaded1, &loaded2) {
                    if !self.has_initialised_zoom {
                        self.reset_zoom(image_area, l1);
                    }
                    draw_dual_page(
                        ui,
                        l1,
                        Some(l2),
                        image_area,
                        self.zoom,
                        PAGE_MARGIN_SIZE as f32,
                        !self.right_to_left,
                        self.pan_offset,
                        &mut self.texture_cache,
                    );
                } else if let Some(l1) = &loaded1 {
                    if !self.has_initialised_zoom {
                        self.reset_zoom(image_area, l1);
                    }
                    draw_single_page(
                        ui,
                        l1,
                        image_area,
                        self.zoom,
                        self.pan_offset,
                        &mut self.texture_cache,
                    );
                } else {
                    draw_spinner(ui, image_area);
                }
            } else if let Some(ref loaded) = single_loaded {
                if !self.has_initialised_zoom {
                    self.reset_zoom(image_area, loaded);
                }
                draw_single_page(
                    ui,
                    loaded,
                    image_area,
                    self.zoom,
                    self.pan_offset,
                    &mut self.texture_cache,
                );
            } else {
                draw_spinner(ui, image_area);
            }
        });

        response_opt.expect("Central panel UI always provides a response")
    }
}

pub(crate) fn same_resolution(first: &LoadedPage, second: &LoadedPage) -> bool {
    first.image.dimensions() == second.image.dimensions()
}

fn horizontal_page_action(left: bool, right: bool, right_to_left: bool) -> Option<ModeAction> {
    let (previous, next) = if right_to_left {
        (right, left)
    } else {
        (left, right)
    };

    if next {
        Some(ModeAction::NextPage)
    } else if previous {
        Some(ModeAction::PreviousPage)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::horizontal_page_action;
    use crate::modes::ModeAction;

    #[test]
    fn horizontal_page_keys_follow_reading_direction() {
        assert_eq!(
            horizontal_page_action(true, false, false),
            Some(ModeAction::PreviousPage)
        );
        assert_eq!(
            horizontal_page_action(false, true, false),
            Some(ModeAction::NextPage)
        );
        assert_eq!(
            horizontal_page_action(true, false, true),
            Some(ModeAction::NextPage)
        );
        assert_eq!(
            horizontal_page_action(false, true, true),
            Some(ModeAction::PreviousPage)
        );
        assert_eq!(horizontal_page_action(false, false, true), None);
    }
}
