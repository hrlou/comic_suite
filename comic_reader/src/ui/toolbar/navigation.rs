use crate::prelude::*;

pub fn ui_navigation(app: &mut CBZViewerApp, ui: &mut Ui) {
    let image_view = &mut app.image_view_mode;
    let direction_label = if image_view.right_to_left {
        "\u{f191}"
    } else {
        "\u{f152}"
    };
    if ui
        .button(direction_label)
        .on_hover_text("Reading direction")
        .clicked()
    {
        image_view.right_to_left = !image_view.right_to_left;
        image_view.texture_cache.clear();
    }

    if ui
        .selectable_label(image_view.double_page_mode, "\u{f518}")
        .on_hover_text("Dual page mode")
        .clicked()
    {
        if image_view.double_page_mode {
            image_view.double_page_mode = false;
            app.current_page = app.current_page.min(app.total_pages.saturating_sub(1));
            image_view.has_initialised_zoom = false;
            image_view.texture_cache.clear();
        } else {
            if app.current_page > 0 && app.current_page % 2 != 0 {
                app.current_page -= 1;
            }
            image_view.double_page_mode = true;
            image_view.has_initialised_zoom = false;
            image_view.texture_cache.clear();
        }
    }
    if ui
        .selectable_label(app.mode == ReaderMode::ThumbnailGrid, "\u{f009}")
        .on_hover_text("Thumbnail mode")
        .clicked()
    {
        app.mode = match app.mode {
            ReaderMode::ImageView => ReaderMode::ThumbnailGrid,
            ReaderMode::ThumbnailGrid => ReaderMode::ImageView,
        };
    }

    let timer_btn = ui
        .selectable_label(app.slideshow_mode, "\u{f017}")
        .on_hover_text(format!("Slideshow mode ({}s)", app.slideshow_interval_secs));
    if timer_btn.clicked() {
        app.slideshow_mode = !app.slideshow_mode;
    }
    if timer_btn.secondary_clicked() {
        app.show_slideshow_interval_popup = true;
    }

    if image_view.double_page_mode
        && ui
            .button("\u{f08e}")
            .on_hover_text("Bump over a single page, use this if there is misalignment")
            .clicked()
        && app.current_page + 1 < app.total_pages
    {
        app.current_page += 1;
        image_view.has_initialised_zoom = false;
        image_view.texture_cache.clear();
    }
}
