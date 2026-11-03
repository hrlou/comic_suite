use crate::prelude::*;

pub struct ImageViewMode {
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

impl CBZViewerApp {
    pub(crate) fn display_image_view(&mut self, ctx: &egui::Context) {
        if self.total_pages > 0 {
            let response = self.display_central_image_area(ctx, self.total_pages);

            if response.hovered()
                && let Some(cursor_pos) = ctx.input(|i| i.pointer.hover_pos())
            {
                let image_view = &mut self.image_view_mode;
                let _zoomed = handle_zoom(
                    &mut image_view.zoom,
                    &mut image_view.pan_offset,
                    cursor_pos,
                    response.rect,
                    ctx.input(|i| i.raw_scroll_delta.y),
                    0.05,
                    10.0,
                    &mut image_view.texture_cache,
                    &mut image_view.has_initialised_zoom,
                );
            }

            self.handle_input_image(ctx);
        }
    }

    fn display_central_image_area(&mut self, ctx: &Context, total_pages: usize) -> egui::Response {
        let mut response_opt = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            let image_area = ui.available_rect_before_wrap();

            let response = ui.allocate_rect(image_area, egui::Sense::click_and_drag());
            response_opt = Some(response.clone());

            let (loaded1, loaded2, single_loaded) = {
                let mut image_lru = self.image_lru.lock().unwrap();
                let page1 = self.current_page;
                let page2 = if page1 + 1 < total_pages {
                    page1 + 1
                } else {
                    usize::MAX
                };

                (
                    image_lru.get(&page1).cloned(),
                    if page2 != usize::MAX {
                        image_lru.get(&page2).cloned()
                    } else {
                        None
                    },
                    image_lru.get(&page1).cloned(),
                )
            };

            let total_size = if self.image_view_mode.double_page_mode {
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

            let image_view = &mut self.image_view_mode;
            handle_pan(
                &mut image_view.pan_offset,
                &mut image_view.drag_start,
                &mut image_view.original_pan_offset,
                &response,
            );

            if response.drag_stopped() {
                clamp_pan(&mut self.image_view_mode, total_size, image_area);
            }

            let image_view = &mut self.image_view_mode;
            if image_view.double_page_mode {
                if let (Some(l1), Some(l2)) = (&loaded1, &loaded2) {
                    if !image_view.has_initialised_zoom {
                        image_view.reset_zoom(image_area, l1);
                    }
                    draw_dual_page(
                        ui,
                        l1,
                        Some(l2),
                        image_area,
                        image_view.zoom,
                        PAGE_MARGIN_SIZE as f32,
                        !image_view.right_to_left,
                        image_view.pan_offset,
                        &mut image_view.texture_cache,
                    );
                } else if let Some(l1) = &loaded1 {
                    if !image_view.has_initialised_zoom {
                        image_view.reset_zoom(image_area, l1);
                    }
                    draw_single_page(
                        ui,
                        l1,
                        image_area,
                        image_view.zoom,
                        image_view.pan_offset,
                        &mut image_view.texture_cache,
                    );
                } else {
                    draw_spinner(ui, image_area);
                }
            } else if let Some(ref loaded) = single_loaded {
                if !image_view.has_initialised_zoom {
                    image_view.reset_zoom(image_area, loaded);
                }
                draw_single_page(
                    ui,
                    loaded,
                    image_area,
                    image_view.zoom,
                    image_view.pan_offset,
                    &mut image_view.texture_cache,
                );
            } else {
                draw_spinner(ui, image_area);
            }
        });

        response_opt.expect("Central panel UI always provides a response")
    }
}
