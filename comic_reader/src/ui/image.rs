//! Image drawing helpers for egui.

use crate::prelude::*;

fn static_page_texture(
    ctx: &Context,
    image: &DynamicImage,
    page_index: usize,
    cache: &mut TextureCache,
    exclude_adjustments: bool,
) -> TextureHandle {
    if let Some(texture) = cache.get_single(page_index) {
        return texture.clone();
    }
    let mut rgba = image.to_rgba8();
    if !exclude_adjustments {
        crate::image_adjustments::apply(&mut rgba, cache.adjustments());
    }
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    let texture = ctx.load_texture(
        format!("page_{page_index}"),
        color,
        egui::TextureOptions::default(),
    );
    cache.set_single(page_index, texture.clone());
    texture
}

/// Draw a centered spinner in the given area.
pub fn draw_spinner(ui: &mut Ui, area: Rect) {
    let spinner_size = 48.0;
    let spinner_rect = Rect::from_center_size(area.center(), Vec2::splat(spinner_size));
    let builder = egui::UiBuilder::default().max_rect(spinner_rect);

    ui.scope_builder(builder, |ui| {
        ui.add(Spinner::new().size(spinner_size).color(Color32::WHITE));
    });
}

/// Macro to handle drawing a static image using the cache.
/// Reduces boilerplate for both single and dual page drawing.
macro_rules! draw_static {
    ($ui:expr, $loaded:expr, $area:expr, $zoom:expr, $pan:expr, $cache:expr, $disp_size:ident, $handle:ident) => {{
        let image = match &$loaded.image {
            PageImage::Static(img) | PageImage::StaticUnadjusted(img) => img,
            _ => return,
        };
        let (w, h) = image.dimensions();
        let $disp_size = Vec2::new(w as f32 * $zoom, h as f32 * $zoom);
        let $handle = static_page_texture(
            $ui.ctx(),
            image,
            $loaded.index,
            $cache,
            matches!(&$loaded.image, PageImage::StaticUnadjusted(_)),
        );

        let rect = Rect::from_center_size($area.center() + $pan, $disp_size);
        let builder = egui::UiBuilder::default().max_rect(rect);

        $ui.scope_builder(builder, |new_ui| {
            new_ui.add(Image::from_texture(&$handle).fit_to_exact_size($disp_size));
        });
    }};
}

/// Macro to generate animation frame drawing for GIF and WebP
macro_rules! draw_anim_at_rect {
    ($variant:ident, $ui:expr, $loaded:expr, $rect:expr) => {
        if let PageImage::$variant {
            frames,
            delays,
            start_time,
        } = &$loaded.image
        {
            if frames.is_empty() {
                warn!(
                    concat!(stringify!($variant), " has no frames: {}"),
                    $loaded.filename
                );
                return;
            }

            // Compute which frame to show based on elapsed time and per-frame delays
            let elapsed = start_time.elapsed().as_millis() as u64;
            let total_duration: u64 = delays.iter().map(|d| *d as u64).sum();
            let t = elapsed % total_duration;

            let mut acc = 0u64;
            let mut idx = 0;
            for (i, delay) in delays.iter().enumerate() {
                let frame_time = *delay as u64;
                if t < acc + frame_time {
                    idx = i;
                    break;
                }
                acc += frame_time;
            }

            let handle = &frames[idx];
            let builder = egui::UiBuilder::default().max_rect($rect);
            $ui.scope_builder(builder, |ui| {
                ui.add(Image::from_texture(handle).fit_to_exact_size($rect.size()));
            });

            // Request repaint for smooth animation
            $ui.ctx().request_repaint();
        }
    };
}

/// Macro to handle dual page drawing logic, including GIF/static/animated WebP dispatch.
macro_rules! draw_page_at_rect {
    ($ui:expr, $loaded:expr, $rect:expr, $disp_size:expr, $handle:expr, $cache:expr, $zoom:expr, $pan:expr) => {
        match &$loaded.image {
            PageImage::AnimatedGif { .. } => {
                draw_gif_at_rect($ui, $loaded, $rect, $zoom, $pan, $cache);
            }
            #[cfg(feature = "webp_animation")]
            PageImage::AnimatedWebP { .. } => {
                draw_webp_anim_at_rect($ui, $loaded, $rect, $zoom, $pan, $cache);
            }
            PageImage::Static(_) | PageImage::StaticUnadjusted(_) => {
                if let Some(handle) = &$handle {
                    let builder = egui::UiBuilder::default().max_rect($rect);

                    $ui.scope_builder(builder, |ui| {
                        ui.add(Image::from_texture(handle).fit_to_exact_size($disp_size));
                    });
                }
            }
        }
    };
}

/// Draw a single page image, using the texture cache for efficiency.
pub fn draw_single_page(
    ui: &mut Ui,
    loaded: &LoadedPage,
    area: Rect,
    zoom: f32,
    pan: Vec2,
    cache: &mut TextureCache,
) {
    match &loaded.image {
        PageImage::AnimatedGif { .. } => draw_gif(ui, loaded, area, zoom, pan, cache),
        #[cfg(feature = "webp_animation")]
        PageImage::AnimatedWebP { .. } => draw_webp_anim(ui, loaded, area, zoom, pan, cache),
        PageImage::Static(_) | PageImage::StaticUnadjusted(_) => {
            draw_static!(ui, loaded, area, zoom, pan, cache, disp_size, handle)
        }
    }
}

/// Draw two pages side by side, using the texture cache for efficiency.
pub fn draw_dual_page(
    ui: &mut Ui,
    loaded_left: &LoadedPage,
    loaded_right: Option<&LoadedPage>,
    area: Rect,
    zoom: f32,
    margin: f32,
    left_first: bool,
    pan: Vec2,
    cache: &mut TextureCache,
) {
    let ctx = ui.ctx().clone();

    // Helper: get display size and texture handle for a page
    fn get_page_data(
        page: &LoadedPage,
        zoom: f32,
        cache: &mut TextureCache,
        ctx: &egui::Context,
    ) -> Option<(Vec2, Option<egui::TextureHandle>)> {
        match &page.image {
            PageImage::Static(img) | PageImage::StaticUnadjusted(img) => {
                let (w, h) = img.dimensions();
                let disp_size = Vec2::new(w as f32 * zoom, h as f32 * zoom);
                let handle = Some(static_page_texture(
                    ctx,
                    img,
                    page.index,
                    cache,
                    matches!(&page.image, PageImage::StaticUnadjusted(_)),
                ));
                Some((disp_size, handle))
            }
            PageImage::AnimatedGif { frames, .. } if !frames.is_empty() => {
                let [w, h] = frames[0].resolution();
                let (w, h) = (w as u32, h as u32);
                Some((Vec2::new(w as f32 * zoom, h as f32 * zoom), None))
            }
            #[cfg(feature = "webp_animation")]
            PageImage::AnimatedWebP { frames, .. } if !frames.is_empty() => {
                let [w, h] = frames[0].resolution();
                Some((Vec2::new(w as f32 * zoom, h as f32 * zoom), None))
            }
            _ => None,
        }
    }

    let (disp_size1, handle1) = match get_page_data(loaded_left, zoom, cache, &ctx) {
        Some(data) => data,
        None => return,
    };

    let (disp_size2, handle2) = if let Some(loaded2) = loaded_right {
        match get_page_data(loaded2, zoom, cache, &ctx) {
            Some(data) => (Some(data.0), data.1),
            None => (None, None),
        }
    } else {
        (None, None)
    };

    let center = area.center() + pan;

    if let (Some(disp_size2), Some(handle2)) = (disp_size2, handle2) {
        let total_width = disp_size1.x + disp_size2.x + margin;
        let left_start = center.x - total_width * 0.5;
        let (left_size, right_size) = if left_first {
            (disp_size1, disp_size2)
        } else {
            (disp_size2, disp_size1)
        };

        let rect_left = egui::Rect::from_min_size(
            egui::pos2(left_start, center.y - left_size.y * 0.5),
            left_size,
        );
        let rect_right = egui::Rect::from_min_size(
            egui::pos2(
                left_start + left_size.x + margin,
                center.y - right_size.y * 0.5,
            ),
            right_size,
        );

        if left_first {
            draw_page_at_rect!(
                ui,
                loaded_left,
                rect_left,
                disp_size1,
                handle1,
                cache,
                zoom,
                pan
            );
            if let Some(loaded2) = loaded_right {
                draw_page_at_rect!(
                    ui,
                    loaded2,
                    rect_right,
                    disp_size2,
                    Some(handle2),
                    cache,
                    zoom,
                    pan
                );
            }
        } else {
            if let Some(loaded2) = loaded_right {
                draw_page_at_rect!(
                    ui,
                    loaded2,
                    rect_left,
                    disp_size2,
                    Some(handle2),
                    cache,
                    zoom,
                    pan
                );
            }
            draw_page_at_rect!(
                ui,
                loaded_left,
                rect_right,
                disp_size1,
                handle1,
                cache,
                zoom,
                pan
            );
        }
    } else {
        // Only one page to show
        let rect = egui::Rect::from_center_size(center, disp_size1);
        draw_page_at_rect!(ui, loaded_left, rect, disp_size1, handle1, cache, zoom, pan);
    }
}

/// Draw a GIF in the given area by forwarding to `draw_gif_at_rect`.
pub fn draw_gif(
    ui: &mut Ui,
    loaded: &LoadedPage,
    area: Rect,
    zoom: f32,
    pan: Vec2,
    cache: &mut TextureCache,
) {
    let (w, h) = if let PageImage::AnimatedGif { frames, .. } = &loaded.image {
        if frames.is_empty() {
            warn!("GIF has no frames: {}", loaded.filename);
            return;
        }
        (
            frames[0].resolution()[0] as f32,
            frames[0].resolution()[1] as f32,
        )
    } else {
        warn!("draw_gif called on non-gif image");
        return;
    };

    let disp_size = Vec2::new(w * zoom, h * zoom);
    let rect = Rect::from_center_size(area.center() + pan, disp_size);

    draw_gif_at_rect(ui, loaded, rect, zoom, pan, cache);
}

/// Draw a GIF at the specified rect, using the macro for animation.
pub fn draw_gif_at_rect(
    ui: &mut Ui,
    loaded: &LoadedPage,
    rect: Rect,
    _zoom: f32,
    _pan: Vec2,
    _cache: &mut TextureCache,
) {
    draw_anim_at_rect!(AnimatedGif, ui, loaded, rect);
}

/// Draw an animated WebP in the given area by forwarding to `draw_webp_anim_at_rect`.
#[cfg(feature = "webp_animation")]
pub fn draw_webp_anim(
    ui: &mut Ui,
    loaded: &LoadedPage,
    area: Rect,
    zoom: f32,
    pan: Vec2,
    cache: &mut TextureCache,
) {
    let (w, h) = if let PageImage::AnimatedWebP { frames, .. } = &loaded.image {
        if frames.is_empty() {
            warn!("WebP animation has no frames: {}", loaded.filename);
            return;
        }
        (
            frames[0].resolution()[0] as f32,
            frames[0].resolution()[1] as f32,
        )
    } else {
        warn!("draw_webp_anim called on non-animated-webp image");
        return;
    };

    let disp_size = Vec2::new(w * zoom, h * zoom);
    let rect = Rect::from_center_size(area.center() + pan, disp_size);

    draw_webp_anim_at_rect(ui, loaded, rect, zoom, pan, cache);
}

/// Draw an animated WebP at the specified rect, using the macro for animation.
#[cfg(feature = "webp_animation")]
pub fn draw_webp_anim_at_rect(
    ui: &mut Ui,
    loaded: &LoadedPage,
    rect: Rect,
    _zoom: f32,
    _pan: Vec2,
    _cache: &mut TextureCache,
) {
    draw_anim_at_rect!(AnimatedWebP, ui, loaded, rect);
}

/// Clamp the pan offset so a useful edge of the image stays visible.
pub fn clamp_pan(
    image_view: &mut crate::modes::ImageViewMode,
    image_dims: (u32, u32),
    viewport_rect: egui::Rect,
) {
    const MIN_VISIBLE_EDGE: f32 = 32.0;

    let (img_w, img_h) = image_dims;
    if img_w == 0 || img_h == 0 {
        return;
    }

    let viewport_size = viewport_rect.size();

    let scaled_w = img_w as f32 * image_view.zoom;
    let scaled_h = img_h as f32 * image_view.zoom;

    let visible_width = (scaled_w.min(viewport_size.x) * 0.1)
        .max(MIN_VISIBLE_EDGE)
        .min(scaled_w)
        .min(viewport_size.x);
    let visible_height = (scaled_h.min(viewport_size.y) * 0.1)
        .max(MIN_VISIBLE_EDGE)
        .min(scaled_h)
        .min(viewport_size.y);
    let max_pan_x = ((scaled_w + viewport_size.x) * 0.5 - visible_width).max(0.0);
    let max_pan_y = ((scaled_h + viewport_size.y) * 0.5 - visible_height).max(0.0);

    image_view.pan_offset.x = image_view.pan_offset.x.clamp(-max_pan_x, max_pan_x);
    image_view.pan_offset.y = image_view.pan_offset.y.clamp(-max_pan_y, max_pan_y);
}

/// Adjust the pan offset based on drag input.
/// Records starting position and moves the view with the drag delta.
pub fn handle_pan(
    pan_offset: &mut Vec2,
    drag_start: &mut Option<egui::Pos2>,
    original_offset: &mut Vec2,
    response: &egui::Response,
) {
    if response.drag_started() {
        *drag_start = response.interact_pointer_pos();
        *original_offset = *pan_offset;
    }

    if response.dragged() {
        if let Some(start_pos) = *drag_start {
            if let Some(current_pos) = response.interact_pointer_pos() {
                let delta = current_pos - start_pos;
                *pan_offset = *original_offset + Vec2::new(delta.x, delta.y);
            }
        }
    }

    if response.drag_stopped() {
        *drag_start = None;
    }
}

/// Handle zooming centered at the cursor position.
/// Adjusts pan so the zoom is focused at the cursor.
/// Returns true if zoom changed.
pub fn handle_zoom(
    zoom: &mut f32,
    pan_offset: &mut egui::Vec2,
    cursor_pos: egui::Pos2,
    area_rect: egui::Rect,
    scroll_delta_y: f32,
    sensitivity: f32,
    min_zoom: f32,
    max_zoom: f32,
    has_initialised_zoom: &mut bool,
) -> bool {
    if scroll_delta_y.abs() < f32::EPSILON {
        return false;
    }

    let old_zoom = *zoom;
    let zoom_factor = (0.0025 * sensitivity * scroll_delta_y)
        .clamp(-20.0, 20.0)
        .exp();
    *zoom = (*zoom * zoom_factor).clamp(min_zoom, max_zoom);

    if (*zoom - old_zoom).abs() > f32::EPSILON {
        // Adjust pan so the zoom is centered at the cursor
        let cursor_rel = egui::vec2(
            cursor_pos.x - area_rect.center().x,
            cursor_pos.y - area_rect.center().y,
        );
        let effective_factor = *zoom / old_zoom;

        *pan_offset = (*pan_offset - cursor_rel) * effective_factor + cursor_rel;
        *has_initialised_zoom = true;
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::{clamp_pan, draw_single_page, handle_zoom};
    use crate::{
        cache::image_cache::{LoadedPage, PageImage},
        config::ImageAdjustments,
        modes::ImageViewMode,
        prelude::{Rect, TextureCache, Vec2},
    };
    use std::sync::Arc;

    #[test]
    fn page_textures_apply_changes_and_leave_gifs_untouched() {
        let ctx = egui::Context::default();
        let image = Arc::new(image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255])),
        ));
        let mut cache = TextureCache::new();
        let mut render = |is_gif, adjustments| {
            cache.set_adjustments(adjustments);
            let page = LoadedPage {
                image: if is_gif {
                    PageImage::StaticUnadjusted(image.clone())
                } else {
                    PageImage::Static(image.clone())
                },
                index: 0,
                filename: "page".to_owned(),
            };
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                draw_single_page(
                    ui,
                    &page,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0)),
                    1.0,
                    Vec2::ZERO,
                    &mut cache,
                );
            });
            let id = cache.get_single(0).unwrap().id();
            let (_, deltas) = output
                .textures_delta
                .set
                .iter()
                .find(|(texture, _)| **texture == id)
                .unwrap();
            let egui::ImageData::Color(color) = &deltas[0].image;
            let pixel = color.pixels()[0];
            output.textures_delta.clear();
            pixel
        };
        assert_eq!(
            render(false, ImageAdjustments::default()),
            egui::Color32::from_rgb(10, 20, 30)
        );
        let invert = ImageAdjustments {
            auto_color: false,
            invert: true,
            brightness: 30,
            contrast: 40,
            saturation: 50,
            gamma: 60,
            warmth: 70,
            sharpening: 80,
        };
        assert_ne!(render(false, invert), egui::Color32::from_rgb(10, 20, 30));
        assert_eq!(
            render(true, ImageAdjustments::default()),
            egui::Color32::from_rgb(10, 20, 30)
        );
        assert_eq!(render(true, invert), egui::Color32::from_rgb(10, 20, 30));
    }

    #[test]
    fn auto_color_toggle_rebuilds_texture_and_restores_original() {
        let ctx = egui::Context::default();
        let image = image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(
                3,
                1,
                vec![0, 0, 0, 255, 255, 255, 255, 255, 80, 80, 80, 255],
            )
            .unwrap(),
        );
        let page = LoadedPage {
            image: PageImage::Static(Arc::new(image)),
            index: 0,
            filename: "page.png".to_owned(),
        };
        let mut cache = TextureCache::new();
        let mut render = |adjustments| {
            cache.set_adjustments(adjustments);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                draw_single_page(
                    ui,
                    &page,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0)),
                    1.0,
                    Vec2::ZERO,
                    &mut cache,
                );
            });
            let id = cache.get_single(0).unwrap().id();
            let (_, deltas) = output
                .textures_delta
                .set
                .iter()
                .find(|(texture, _)| **texture == id)
                .expect("page texture uploaded");
            let egui::ImageData::Color(color) = &deltas[0].image;
            let pixel = color.pixels()[2];
            output.textures_delta.clear();
            pixel
        };
        assert_eq!(
            render(ImageAdjustments::default()),
            egui::Color32::from_gray(80)
        );
        assert_eq!(
            render(ImageAdjustments {
                brightness: 25,
                ..ImageAdjustments::default()
            }),
            egui::Color32::from_gray(112)
        );
        assert_eq!(
            render(ImageAdjustments::default()),
            egui::Color32::from_gray(80)
        );
        assert_eq!(
            render(ImageAdjustments {
                auto_color: true,
                invert: false,
                ..ImageAdjustments::default()
            }),
            egui::Color32::from_gray(73)
        );
        assert_eq!(
            render(ImageAdjustments::default()),
            egui::Color32::from_gray(80)
        );
    }

    #[test]
    fn animation_uses_original_frame_texture_with_adjustments_enabled() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "animation",
            egui::ColorImage::from_rgba_unmultiplied([1, 1], &[10, 20, 30, 255]),
            egui::TextureOptions::default(),
        );
        let gif = PageImage::AnimatedGif {
            frames: vec![texture.clone()],
            delays: vec![1000],
            start_time: std::time::Instant::now(),
        };
        let images = vec![
            gif,
            #[cfg(feature = "webp_animation")]
            PageImage::AnimatedWebP {
                frames: vec![texture.clone()],
                delays: vec![1000],
                start_time: std::time::Instant::now(),
            },
        ];
        for image in images {
            let page = LoadedPage {
                image,
                index: 0,
                filename: "animated".to_owned(),
            };
            let mut cache = TextureCache::new();
            cache.set_adjustments(ImageAdjustments {
                auto_color: true,
                invert: true,
                brightness: 50,
                contrast: 50,
                saturation: 50,
                gamma: 50,
                warmth: 50,
                sharpening: 50,
            });
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                draw_single_page(
                    ui,
                    &page,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0)),
                    10.0,
                    Vec2::ZERO,
                    &mut cache,
                );
            });
            let shapes = std::mem::take(&mut output.shapes);
            let meshes = ctx.tessellate(shapes, output.pixels_per_point);
            assert!(meshes.iter().any(|primitive| {
                matches!(&primitive.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture.id())
            }));
            assert!(cache.get_single(0).is_none());
            output.textures_delta.clear();
        }
    }

    #[test]
    fn zoom_keeps_the_cursor_point_stationary() {
        let mut zoom = 1.0;
        let mut pan = Vec2::ZERO;
        let mut initialized = false;
        let area = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(100.0, 100.0));

        assert!(handle_zoom(
            &mut zoom,
            &mut pan,
            egui::pos2(100.0, 50.0),
            area,
            1.0,
            1.0,
            0.05,
            3.0,
            &mut initialized,
        ));

        assert!((zoom - 0.0025_f32.exp()).abs() < 0.00001);
        assert!((pan.x - 50.0 * (1.0 - zoom)).abs() < 0.0001);
        assert!(initialized);
    }

    #[test]
    fn zoom_does_not_change_without_scroll_and_respects_limits() {
        let mut zoom = 3.0;
        let mut pan = Vec2::ZERO;
        let mut initialized = false;
        let area = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0));
        let cursor = area.center();

        assert!(!handle_zoom(
            &mut zoom,
            &mut pan,
            cursor,
            area,
            0.0,
            1.0,
            0.05,
            3.0,
            &mut initialized,
        ));
        assert!(!handle_zoom(
            &mut zoom,
            &mut pan,
            cursor,
            area,
            10.0,
            1.0,
            0.05,
            3.0,
            &mut initialized,
        ));
        assert_eq!(zoom, 3.0);
    }

    #[test]
    fn wheel_zoom_is_gentle_adjustable_reversible_and_frame_independent() {
        let area = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0));
        let apply = |zoom: &mut f32, delta: f32, sensitivity: f32| {
            let mut pan = Vec2::ZERO;
            let mut initialized = false;
            handle_zoom(
                zoom,
                &mut pan,
                area.center(),
                area,
                delta,
                sensitivity,
                0.05,
                10.0,
                &mut initialized,
            );
        };

        let mut default_zoom = 1.0;
        apply(&mut default_zoom, 40.0, 1.0);
        assert!((default_zoom - 1.105_171).abs() < 0.00001);
        let mut slow_zoom = 1.0;
        apply(&mut slow_zoom, 40.0, 0.25);
        let mut fast_zoom = 1.0;
        apply(&mut fast_zoom, 40.0, 3.0);
        assert!(1.0 < slow_zoom && slow_zoom < default_zoom && default_zoom < fast_zoom);
        let mut split_zoom = 1.0;
        for _ in 0..4 {
            apply(&mut split_zoom, 10.0, 1.0);
        }
        assert!((split_zoom - default_zoom).abs() < 0.00001);
        apply(&mut default_zoom, -40.0, 1.0);
        assert!((default_zoom - 1.0).abs() < 0.00001);
    }

    #[test]
    fn pan_clamp_keeps_a_grabbable_image_edge_visible() {
        let mut image_view = ImageViewMode::new();
        image_view.zoom = 2.0;
        image_view.pan_offset = Vec2::new(1000.0, -1000.0);
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(200.0));

        clamp_pan(&mut image_view, (100, 100), viewport);

        assert_eq!(image_view.pan_offset, Vec2::new(168.0, -168.0));
    }

    #[test]
    fn pan_clamp_keeps_a_small_image_edge_visible() {
        let mut image_view = ImageViewMode::new();
        image_view.pan_offset = Vec2::new(-1000.0, 1000.0);
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(200.0));

        clamp_pan(&mut image_view, (100, 100), viewport);

        assert_eq!(image_view.pan_offset, Vec2::new(-118.0, 118.0));
    }

    #[test]
    fn pan_clamp_keeps_more_of_a_page_visible_at_high_zoom() {
        let mut image_view = ImageViewMode::new();
        image_view.zoom = 10.0;
        image_view.pan_offset = Vec2::splat(100_000.0);
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(800.0));

        clamp_pan(&mut image_view, (1000, 1000), viewport);

        assert_eq!(image_view.pan_offset, Vec2::splat(5320.0));
    }
}
