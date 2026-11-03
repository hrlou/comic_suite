use crate::prelude::*;

pub fn ui_navigation(app: &mut CBZViewerApp, ui: &mut Ui) {
    let direction_label = if app.right_to_left {
        "\u{f191}"
    } else {
        "\u{f152}"
    };
    if ui
        .button(direction_label)
        .on_hover_text("Reading direction")
        .clicked()
    {
        app.right_to_left = !app.right_to_left;
        app.texture_cache.clear();
    }

    if ui
        .selectable_label(app.double_page_mode, "\u{f518}")
        .on_hover_text("Dual page mode")
        .clicked()
    {
        if app.double_page_mode {
            app.double_page_mode = false;
            app.current_page = app.current_page.min(app.total_pages.saturating_sub(1));
            app.has_initialised_zoom = false;
            app.texture_cache.clear();
        } else {
            if app.current_page > 0 && app.current_page % 2 != 0 {
                app.current_page -= 1;
            }
            app.double_page_mode = true;
            app.has_initialised_zoom = false;
            app.texture_cache.clear();
        }
    }
    if ui
        .selectable_label(app.show_thumbnail_grid, "\u{f009}")
        .on_hover_text("Thumbnail mode")
        .clicked()
    {
        app.show_thumbnail_grid = !app.show_thumbnail_grid;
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

    if app.double_page_mode
        && ui
            .button("\u{f08e}")
            .on_hover_text("Bump over a single page, use this if there is misalignment")
            .clicked()
        && app.current_page + 1 < app.total_pages
    {
        app.current_page += 1;
        app.has_initialised_zoom = false;
        app.texture_cache.clear();
    }
}
