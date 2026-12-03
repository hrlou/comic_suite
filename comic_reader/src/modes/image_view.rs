//! Single- and double-page presentation, zoom/pan state, and image-area input.

use crate::{
    cache::SharedImageCache,
    modes::{CustomSpreadLayout, ModeAction},
    prelude::*,
};

const KEYBOARD_ZOOM_FACTOR: f32 = 1.2;
const KEYBOARD_PAN_SPEED: f32 = 500.0;

/// State local to the image-reading mode.
pub(crate) struct ImageViewMode {
    pub(crate) texture_cache: TextureCache,
    pub(crate) zoom: f32,
    pub(crate) pan_offset: Vec2,
    pub(crate) original_pan_offset: Vec2,
    pub(crate) drag_start: Option<egui::Pos2>,
    pub(crate) double_page_mode: bool,
    pub(crate) spread_mode: SpreadMode,
    pub(crate) spread_alignment: SpreadAlignment,
    pub(crate) aligned_spreads: CustomSpreadLayout,
    pub(crate) custom_spreads: CustomSpreadLayout,
    pub(crate) inspection_pair: Option<(usize, usize)>,
    pub(crate) right_to_left: bool,
    pub(crate) has_initialised_zoom: bool,
    pending_pair_fit: bool,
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
            spread_mode: SpreadMode::default(),
            spread_alignment: SpreadAlignment::default(),
            aligned_spreads: CustomSpreadLayout::default(),
            custom_spreads: CustomSpreadLayout::default(),
            inspection_pair: None,
            right_to_left: DEFAULT_RIGHT_TO_LEFT,
            has_initialised_zoom: false,
            pending_pair_fit: false,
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

    pub(crate) fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan_offset = Vec2::ZERO;
        self.original_pan_offset = Vec2::ZERO;
        self.drag_start = None;
        self.has_initialised_zoom = false;
        self.pending_pair_fit = false;
    }

    pub(crate) fn on_manual_zoom(&mut self) {
        self.has_initialised_zoom = true;
        self.pending_pair_fit = false;
    }

    pub(crate) fn step_zoom(&mut self, zoom_in: bool) {
        let old_zoom = self.zoom;
        let factor = if zoom_in {
            KEYBOARD_ZOOM_FACTOR
        } else {
            1.0 / KEYBOARD_ZOOM_FACTOR
        };
        self.zoom = (old_zoom * factor).clamp(0.05, 10.0);
        if (self.zoom - old_zoom).abs() > f32::EPSILON {
            self.pan_offset *= self.zoom / old_zoom;
            self.on_manual_zoom();
        }
    }

    pub(crate) fn on_page_changed(&mut self) {
        self.has_initialised_zoom = false;
        self.pending_pair_fit = false;
        self.texture_cache.clear();
        self.pan_offset = Vec2::ZERO;
    }

    pub(crate) fn spread_start(&self, page: usize) -> usize {
        match self.spread_mode {
            SpreadMode::Aligned => self.aligned_spreads.spread_start(page),
            SpreadMode::Custom => self.custom_spreads.spread_start(page),
        }
    }

    pub(crate) fn paired_page(&self, page: usize, total_pages: usize) -> Option<usize> {
        if let Some((first, second)) = self.inspection_pair
            && page == first
        {
            return (second < total_pages).then_some(second);
        }
        if !self.double_page_mode {
            return None;
        }
        match self.spread_mode {
            SpreadMode::Aligned => self
                .aligned_spreads
                .second_page(page)
                .filter(|next| *next < total_pages),
            SpreadMode::Custom => self
                .custom_spreads
                .second_page(page)
                .filter(|next| *next < total_pages),
        }
    }
}

impl ImageViewMode {
    pub(crate) fn show(
        &mut self,
        root_ui: &mut egui::Ui,
        image_lru: SharedImageCache,
        current_page: usize,
        total_pages: usize,
        arrow_keys_follow_reading_direction: bool,
        zoom_sensitivity: f32,
    ) -> ModeAction {
        let ctx = root_ui.ctx().clone();
        let ctx = &ctx;
        if total_pages == 0 {
            return ModeAction::None;
        }

        if !ctx.egui_wants_keyboard_input()
            && !ctx.any_popup_open()
            && crate::controls::pressed(ctx, crate::controls::ControlAction::ResetZoom)
        {
            self.reset_view();
        }

        self.display_central_image_area(
            root_ui,
            image_lru,
            current_page,
            total_pages,
            zoom_sensitivity,
        );

        let right_to_left = self.right_to_left;
        {
            use crate::controls::{ControlAction, pressed};
            if ctx.egui_wants_keyboard_input() {
                return ModeAction::None;
            }
            let left = pressed(ctx, ControlAction::Left);
            let right = pressed(ctx, ControlAction::Right);
            if let Some(action) = horizontal_page_action(
                left,
                right,
                right_to_left,
                arrow_keys_follow_reading_direction,
            ) {
                action
            } else if pressed(ctx, ControlAction::Back) {
                ModeAction::ShowThumbnails
            } else {
                ModeAction::None
            }
        }
    }

    fn display_central_image_area(
        &mut self,
        root_ui: &mut Ui,
        image_lru: SharedImageCache,
        current_page: usize,
        total_pages: usize,
        zoom_sensitivity: f32,
    ) {
        let ctx = root_ui.ctx().clone();
        egui::CentralPanel::default().show(root_ui, |ui| {
            let image_area = ui.available_rect_before_wrap();

            let response = ui.allocate_rect(image_area, egui::Sense::click_and_drag());

            let second_page = self.paired_page(current_page, total_pages);
            let (loaded1, loaded2) = {
                let mut image_lru = image_lru.lock().unwrap();
                (
                    image_lru.get(&current_page).cloned(),
                    second_page.and_then(|page| image_lru.get(&page).cloned()),
                )
            };

            let should_pair = second_page.is_some()
                && matches!(
                    (&loaded1, &loaded2),
                    (Some(first), Some(second)) if can_render_pair(first, second)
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
            } else if let Some(ref l) = loaded1 {
                l.image.dimensions()
            } else {
                (0, 0)
            };

            let previous_pan = self.pan_offset;
            handle_pan(
                &mut self.pan_offset,
                &mut self.drag_start,
                &mut self.original_pan_offset,
                &response,
            );
            if self.pan_offset != previous_pan {
                self.pending_pair_fit = false;
            }

            if response.hovered()
                && let Some(cursor_pos) = ctx.input(|input| input.pointer.hover_pos())
            {
                if handle_zoom(
                    &mut self.zoom,
                    &mut self.pan_offset,
                    cursor_pos,
                    image_area,
                    ctx.input(|input| input.smooth_scroll_delta.y),
                    zoom_sensitivity,
                    0.05,
                    10.0,
                    &mut self.has_initialised_zoom,
                ) {
                    self.on_manual_zoom();
                }
            }

            if self.pending_pair_fit && loaded2.is_some() {
                self.has_initialised_zoom = false;
                self.pending_pair_fit = false;
            }
            if !self.has_initialised_zoom
                && !(self.inspection_pair.is_some() && second_page.is_some() && loaded2.is_none())
                && let Some(loaded) = &loaded1
            {
                if should_pair {
                    let avail = image_area.size();
                    self.zoom = ((avail.x - PAGE_MARGIN_SIZE as f32).max(0.0)
                        / total_size.0 as f32)
                        .min(avail.y / total_size.1 as f32)
                        .min(1.0);
                    self.pan_offset = Vec2::ZERO;
                    self.has_initialised_zoom = true;
                } else {
                    self.reset_zoom(image_area, loaded);
                    self.pending_pair_fit = second_page.is_some() && loaded2.is_none();
                }
            }

            if loaded1.is_some() && !ctx.egui_wants_keyboard_input() && !ctx.any_popup_open() {
                use crate::controls::{ControlAction, held, pressed};
                if pressed(&ctx, ControlAction::ImageZoomIn) {
                    self.step_zoom(true);
                } else if pressed(&ctx, ControlAction::ImageZoomOut) {
                    self.step_zoom(false);
                }
                let direction = egui::vec2(
                    held(&ctx, ControlAction::PanLeft) as i32 as f32
                        - held(&ctx, ControlAction::PanRight) as i32 as f32,
                    held(&ctx, ControlAction::PanUp) as i32 as f32
                        - held(&ctx, ControlAction::PanDown) as i32 as f32,
                );
                if direction != Vec2::ZERO {
                    let elapsed = ctx.input(|input| input.stable_dt).clamp(0.0, 0.1);
                    self.pan_offset += direction.normalized() * (KEYBOARD_PAN_SPEED * elapsed);
                    self.pending_pair_fit = false;
                    ctx.request_repaint();
                }
            }

            if total_size.0 > 0 && total_size.1 > 0 {
                clamp_pan(self, total_size, image_area);
            }

            if self.double_page_mode || second_page.is_some() {
                if should_pair && let (Some(l1), Some(l2)) = (&loaded1, &loaded2) {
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
            } else if let Some(ref loaded) = loaded1 {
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
    }
}

fn can_render_pair(first: &LoadedPage, second: &LoadedPage) -> bool {
    !matches!(&first.image, PageImage::AnimatedGif { .. })
        && !matches!(&second.image, PageImage::AnimatedGif { .. })
}

fn horizontal_page_action(
    left: bool,
    right: bool,
    right_to_left: bool,
    arrow_keys_follow_reading_direction: bool,
) -> Option<ModeAction> {
    let (previous, next) = if right_to_left && arrow_keys_follow_reading_direction {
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
    use super::{ImageViewMode, can_render_pair, horizontal_page_action};
    use crate::{cache::image_cache::PageImage, modes::ModeAction, prelude::LoadedPage};
    use image::{DynamicImage, RgbaImage};

    #[test]
    fn image_keyboard_zoom_and_pan_respect_bindings_and_focus() {
        use crate::controls::{ControlAction, Controls, set_context_controls};
        let cache = crate::cache::image_cache::new_image_cache(4);
        cache.lock().unwrap().put(0, test_page(0, 800, 800));
        let run = |controls: &Controls, key, modifiers, focused| {
            let ctx = egui::Context::default();
            set_context_controls(&ctx, controls);
            let mut mode = ImageViewMode::new();
            mode.zoom = 1.0;
            mode.has_initialised_zoom = true;
            let mut action = ModeAction::None;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 400.0),
                    )),
                    events: vec![
                        egui::Event::ModifiersChanged(modifiers),
                        egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        },
                    ],
                    ..Default::default()
                },
                |ui| {
                    if focused {
                        ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("text")));
                    }
                    action = mode.show(ui, cache.clone(), 0, 1, true, 1.0);
                },
            )
            .drop_without_applying_deltas();
            (mode.zoom, mode.pan_offset, action)
        };
        let mut controls = Controls::default();
        let none = egui::Modifiers::NONE;
        assert!(run(&controls, egui::Key::Plus, egui::Modifiers::SHIFT, false).0 > 1.0);
        assert!(run(&controls, egui::Key::Minus, none, false).0 < 1.0);
        for (key, direction) in [
            (egui::Key::W, egui::vec2(0.0, 1.0)),
            (egui::Key::A, egui::vec2(1.0, 0.0)),
            (egui::Key::S, egui::vec2(0.0, -1.0)),
            (egui::Key::D, egui::vec2(-1.0, 0.0)),
        ] {
            let (_, offset, action) = run(&controls, key, none, false);
            assert!(offset.dot(direction) > 0.0, "{key:?}: {offset:?}");
            assert_eq!(action, ModeAction::None);
        }
        assert_eq!(
            run(&controls, egui::Key::S, egui::Modifiers::CTRL, false).1,
            egui::Vec2::ZERO
        );
        assert_eq!(run(&controls, egui::Key::W, none, true).1, egui::Vec2::ZERO);
        assert_eq!(run(&controls, egui::Key::Equals, none, true).0, 1.0);
        controls
            .assign(ControlAction::PanUp, egui::Key::U, none)
            .unwrap();
        controls
            .assign(ControlAction::ImageZoomIn, egui::Key::I, none)
            .unwrap();
        assert_eq!(
            run(&controls, egui::Key::W, none, false).1,
            egui::Vec2::ZERO
        );
        assert!(run(&controls, egui::Key::U, none, false).1.y > 0.0);
        assert_eq!(run(&controls, egui::Key::Equals, none, false).0, 1.0);
        assert!(run(&controls, egui::Key::I, none, false).0 > 1.0);
    }

    #[test]
    fn image_step_zoom_is_centered_reversible_and_bounded() {
        let mut mode = ImageViewMode::new();
        mode.zoom = 1.0;
        mode.pan_offset = egui::vec2(40.0, -20.0);
        mode.step_zoom(true);
        assert!((mode.zoom - 1.2).abs() < 0.0001);
        assert!((mode.pan_offset.x - 48.0).abs() < 0.0001);
        mode.step_zoom(false);
        assert!((mode.zoom - 1.0).abs() < 0.0001);
        assert!((mode.pan_offset.x - 40.0).abs() < 0.0001);
        mode.zoom = 10.0;
        mode.step_zoom(true);
        assert_eq!(mode.zoom, 10.0);
        mode.zoom = 0.05;
        mode.step_zoom(false);
        assert_eq!(mode.zoom, 0.05);
    }

    #[test]
    fn image_pan_continues_while_held_and_stops_on_release() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        cache.lock().unwrap().put(0, test_page(0, 800, 800));
        let mut mode = ImageViewMode::new();
        mode.has_initialised_zoom = true;
        let frame = |mode: &mut ImageViewMode, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    mode.show(ui, cache.clone(), 0, 1, true, 1.0);
                },
            )
            .drop_without_applying_deltas();
        };
        let event = |pressed| egui::Event::Key {
            key: egui::Key::D,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut mode, vec![event(true)]);
        let first = mode.pan_offset.x;
        frame(&mut mode, Vec::new());
        assert!(mode.pan_offset.x < first);
        frame(&mut mode, vec![event(false)]);
        let released = mode.pan_offset;
        frame(&mut mode, Vec::new());
        assert_eq!(mode.pan_offset, released);
    }

    #[test]
    fn reset_shortcut_refits_image_and_respects_remapping_and_focus() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        cache.lock().unwrap().put(
            0,
            LoadedPage {
                index: 0,
                filename: "page.png".into(),
                image: PageImage::Static(std::sync::Arc::new(DynamicImage::new_rgba8(800, 400))),
            },
        );
        let mut controls = crate::controls::Controls::default();
        let mut mode = ImageViewMode::new();
        let frame =
            |mode: &mut ImageViewMode, controls: &crate::controls::Controls, key, focused| {
                crate::controls::set_context_controls(&ctx, controls);
                let mut action = ModeAction::None;
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(400.0, 400.0),
                        )),
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                        ..Default::default()
                    },
                    |ui| {
                        if focused {
                            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("text")));
                        } else {
                            ctx.memory_mut(|memory| {
                                if let Some(id) = memory.focused() {
                                    memory.surrender_focus(id);
                                }
                            });
                        }
                        action = mode.show(ui, cache.clone(), 0, 1, true, 1.0);
                    },
                )
                .drop_without_applying_deltas();
                action
            };
        mode.zoom = 2.0;
        mode.pan_offset = egui::vec2(25.0, 30.0);
        mode.has_initialised_zoom = true;
        assert_eq!(
            frame(&mut mode, &controls, egui::Key::Space, false),
            ModeAction::None
        );
        assert!(mode.zoom > 0.4 && mode.zoom < 0.51);
        assert_eq!(mode.pan_offset, egui::Vec2::ZERO);
        controls
            .assign(
                crate::controls::ControlAction::ResetZoom,
                egui::Key::R,
                egui::Modifiers::NONE,
            )
            .unwrap();
        mode.zoom = 2.0;
        mode.pan_offset = egui::vec2(25.0, 30.0);
        assert_eq!(
            frame(&mut mode, &controls, egui::Key::Space, false),
            ModeAction::None
        );
        assert_eq!(mode.zoom, 2.0);
        assert_eq!(
            frame(&mut mode, &controls, egui::Key::R, true),
            ModeAction::None
        );
        assert_eq!(mode.zoom, 2.0);
        assert_eq!(
            frame(&mut mode, &controls, egui::Key::R, false),
            ModeAction::None
        );
        assert!(mode.zoom > 0.4 && mode.zoom < 0.51);
        assert_eq!(mode.pan_offset, egui::Vec2::ZERO);
    }

    #[test]
    fn reset_shortcut_refits_and_centers_a_stitched_inspection() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        for index in 0..2 {
            cache.lock().unwrap().put(
                index,
                LoadedPage {
                    index,
                    filename: format!("{index}.png"),
                    image: PageImage::Static(std::sync::Arc::new(DynamicImage::new_rgba8(
                        800, 400,
                    ))),
                },
            );
        }
        let mut mode = ImageViewMode::new();
        mode.inspection_pair = Some((0, 1));
        mode.zoom = 2.0;
        mode.pan_offset = egui::vec2(50.0, 20.0);
        mode.original_pan_offset = mode.pan_offset;
        mode.drag_start = Some(egui::pos2(10.0, 10.0));
        mode.has_initialised_zoom = true;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 400.0),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                assert_eq!(
                    mode.show(ui, cache.clone(), 0, 2, true, 1.0),
                    ModeAction::None
                )
            },
        )
        .drop_without_applying_deltas();
        assert!(mode.zoom > 0.2 && mode.zoom < 0.25);
        assert_eq!(mode.pan_offset, egui::Vec2::ZERO);
        assert_eq!(mode.original_pan_offset, egui::Vec2::ZERO);
        assert_eq!(mode.drag_start, None);
    }

    #[test]
    fn dual_page_reset_refits_both_pages_even_if_the_second_loads_later() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        cache.lock().unwrap().put(0, test_page(0, 800, 400));
        let mut mode = ImageViewMode::new();
        mode.double_page_mode = true;
        mode.spread_mode = crate::prelude::SpreadMode::Custom;
        mode.custom_spreads = crate::modes::CustomSpreadLayout::from_manifest(
            &["first.png".into(), "second.png".into()],
            &[[1, 2]],
        );
        let render = |mode: &mut ImageViewMode, reset: bool| {
            let events = if reset {
                vec![egui::Event::Key {
                    key: egui::Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]
            } else {
                Vec::new()
            };
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    mode.show(ui, cache.clone(), 0, 2, true, 1.0);
                },
            )
            .drop_without_applying_deltas();
        };
        mode.zoom = 2.0;
        mode.pan_offset = egui::vec2(50.0, 20.0);
        mode.has_initialised_zoom = true;
        render(&mut mode, true);
        assert!(mode.pending_pair_fit);
        assert!(mode.zoom > 0.4 && mode.zoom < 0.51);
        cache.lock().unwrap().put(1, test_page(1, 800, 400));
        render(&mut mode, false);
        assert!(!mode.pending_pair_fit);
        assert!(mode.zoom > 0.2 && mode.zoom < 0.25);
        assert_eq!(mode.pan_offset, egui::Vec2::ZERO);
        mode.zoom = 2.0;
        mode.pan_offset = egui::vec2(50.0, 20.0);
        render(&mut mode, true);
        assert!(mode.zoom > 0.2 && mode.zoom < 0.25);
        assert_eq!(mode.pan_offset, egui::Vec2::ZERO);
        cache.lock().unwrap().pop(&1);
        mode.on_page_changed();
        render(&mut mode, false);
        assert!(mode.pending_pair_fit);
        mode.zoom = 0.75;
        mode.on_manual_zoom();
        cache.lock().unwrap().put(1, test_page(1, 800, 400));
        render(&mut mode, false);
        assert_eq!(mode.zoom, 0.75);
        assert!(!mode.pending_pair_fit);
    }

    #[test]
    fn zoom_reuses_both_page_textures_across_frames() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        for index in 0..2 {
            cache.lock().unwrap().put(
                index,
                LoadedPage {
                    index,
                    filename: format!("{index}.png"),
                    image: PageImage::Static(std::sync::Arc::new(DynamicImage::new_rgba8(20, 20))),
                },
            );
        }
        let mut mode = ImageViewMode::new();
        mode.inspection_pair = Some((0, 1));
        let render = |mode: &mut ImageViewMode| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    mode.show(ui, cache.clone(), 0, 2, true, 1.0);
                },
            )
        };
        let mut first = render(&mut mode);
        let page_textures = first
            .textures_delta
            .set
            .iter()
            .filter(|(_, deltas)| {
                deltas
                    .iter()
                    .any(|delta| delta.image.resolution() == [20, 20])
            })
            .count();
        first.textures_delta.clear();
        assert_eq!(page_textures, 2);
        let previous_zoom = mode.zoom;
        assert!(crate::ui::handle_zoom(
            &mut mode.zoom,
            &mut mode.pan_offset,
            egui::pos2(200.0, 200.0),
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0)),
            1.0,
            1.0,
            0.05,
            10.0,
            &mut mode.has_initialised_zoom,
        ));
        assert!(mode.zoom > previous_zoom);
        let mut second = render(&mut mode);
        let page_uploads = second
            .textures_delta
            .set
            .iter()
            .filter(|(_, deltas)| {
                deltas
                    .iter()
                    .any(|delta| delta.image.resolution() == [20, 20])
            })
            .count();
        second.textures_delta.clear();
        assert_eq!(page_uploads, 0);
    }

    #[test]
    fn inspection_renders_both_pages_in_rtl_order_with_their_own_sizes() {
        let ctx = egui::Context::default();
        let cache = crate::cache::image_cache::new_image_cache(4);
        {
            let mut images = cache.lock().unwrap();
            for (index, width, height) in [(2, 200, 100), (0, 100, 200)] {
                images.put(
                    index,
                    LoadedPage {
                        index,
                        filename: format!("{index}.png"),
                        image: PageImage::Static(std::sync::Arc::new(DynamicImage::new_rgba8(
                            width, height,
                        ))),
                    },
                );
            }
        }
        let mut mode = ImageViewMode::new();
        mode.double_page_mode = false;
        mode.inspection_pair = Some((2, 0));
        mode.right_to_left = true;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| {
                mode.show(ui, cache.clone(), 2, 3, true, 1.0);
            },
        );
        let texture = |size| {
            output
                .textures_delta
                .set
                .iter()
                .find(|(_, deltas)| deltas.iter().any(|delta| delta.image.resolution() == size))
                .map(|(id, _)| *id)
                .unwrap()
        };
        let first = texture([200, 100]);
        let second = texture([100, 200]);
        output.textures_delta.clear();
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        let bounds = |texture_id| {
            let mesh = primitives
                .iter()
                .find_map(|primitive| match &primitive.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture_id => {
                        Some(mesh)
                    }
                    _ => None,
                })
                .unwrap();
            egui::Rect::from_min_max(
                egui::pos2(
                    mesh.vertices
                        .iter()
                        .map(|vertex| vertex.pos.x)
                        .fold(f32::INFINITY, f32::min),
                    mesh.vertices
                        .iter()
                        .map(|vertex| vertex.pos.y)
                        .fold(f32::INFINITY, f32::min),
                ),
                egui::pos2(
                    mesh.vertices
                        .iter()
                        .map(|vertex| vertex.pos.x)
                        .fold(f32::NEG_INFINITY, f32::max),
                    mesh.vertices
                        .iter()
                        .map(|vertex| vertex.pos.y)
                        .fold(f32::NEG_INFINITY, f32::max),
                ),
            )
        };
        let first_rect = bounds(first);
        let second_rect = bounds(second);
        assert!(second_rect.right() <= first_rect.left() + 1.1);
        assert!((first_rect.width() - 200.0).abs() <= 1.1);
        assert!((first_rect.height() - 100.0).abs() <= 1.1);
        assert!((second_rect.width() - 100.0).abs() <= 1.1);
        assert!((second_rect.height() - 200.0).abs() <= 1.1);
    }

    #[test]
    fn horizontal_page_keys_follow_reading_direction() {
        assert_eq!(
            horizontal_page_action(true, false, false, true),
            Some(ModeAction::PreviousPage)
        );
        assert_eq!(
            horizontal_page_action(false, true, false, true),
            Some(ModeAction::NextPage)
        );
        assert_eq!(
            horizontal_page_action(true, false, true, true),
            Some(ModeAction::NextPage)
        );
        assert_eq!(
            horizontal_page_action(false, true, true, true),
            Some(ModeAction::PreviousPage)
        );
        assert_eq!(horizontal_page_action(false, false, true, true), None);
    }

    #[test]
    fn horizontal_page_keys_can_ignore_reading_direction() {
        assert_eq!(
            horizontal_page_action(true, false, true, false),
            Some(ModeAction::PreviousPage)
        );
        assert_eq!(
            horizontal_page_action(false, true, true, false),
            Some(ModeAction::NextPage)
        );
    }

    #[test]
    fn image_view_pairs_static_pages_with_different_resolutions() {
        let first = test_page(0, 100, 100);
        let second = test_page(1, 200, 100);

        assert!(can_render_pair(&first, &second));
    }

    #[test]
    fn image_view_does_not_pair_animated_gif_pages() {
        let first = test_page(0, 100, 100);
        let mut second = test_page(1, 200, 100);
        second.image = PageImage::AnimatedGif {
            frames: Vec::new(),
            delays: Vec::new(),
            start_time: std::time::Instant::now(),
        };

        assert!(!can_render_pair(&first, &second));
    }

    fn test_page(index: usize, width: u32, height: u32) -> LoadedPage {
        LoadedPage {
            image: PageImage::Static(std::sync::Arc::new(DynamicImage::ImageRgba8(
                RgbaImage::new(width, height),
            ))),
            index,
            filename: format!("{index}.png"),
        }
    }
}
