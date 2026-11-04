//! Current-page navigation and mode switching controls.

use crate::{modes::ReaderMode, prelude::*};

pub fn ui_navigation(app: &mut CBZViewerApp, ui: &mut Ui) {
    if ui
        .selectable_label(app.mode == ReaderMode::FolderBrowser, "\u{f07b}")
        .on_hover_text("Browse folders")
        .clicked()
    {
        app.mode = if app.mode == ReaderMode::FolderBrowser {
            if app.archive_path.is_some() {
                ReaderMode::ImageView
            } else {
                ReaderMode::Home
            }
        } else {
            ReaderMode::FolderBrowser
        };
    }

    ui.add_enabled_ui(app.archive_path.is_some(), |ui| {
        let direction_label = if app.image_view_mode.right_to_left {
            "\u{f191}"
        } else {
            "\u{f152}"
        };
        if ui
            .selectable_label(app.mode == ReaderMode::ThumbnailGrid, "\u{f009}")
            .on_hover_text("Thumbnail mode")
            .clicked()
        {
            app.mode = app.mode.toggle_thumbnail_grid();
        }

        if ui
            .button(direction_label)
            .on_hover_text("Reading direction")
            .clicked()
        {
            set_reading_direction(app, !app.image_view_mode.right_to_left);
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

        if ui
            .selectable_label(app.image_view_mode.double_page_mode, "\u{f518}")
            .on_hover_text("Dual page mode")
            .clicked()
        {
            set_double_page_mode(app, !app.image_view_mode.double_page_mode);
        }

        if app.image_view_mode.double_page_mode
            && ui
                .button("\u{f08e}")
                .on_hover_text("Advance one page to correct a spread alignment")
                .clicked()
            && app.current_page + 1 < app.total_pages
        {
            app.current_page += 1;
            app.image_view_mode.has_initialised_zoom = false;
            app.image_view_mode.texture_cache.clear();
        }
    });
}

pub(crate) fn set_double_page_mode(app: &mut CBZViewerApp, enabled: bool) {
    if app.image_view_mode.double_page_mode == enabled {
        return;
    }

    let mut config = app.config.clone();
    config.double_page_mode = enabled;
    if let Err(error) = config.save() {
        if let Ok(mut logger) = app.ui_logger.lock() {
            logger.error(format!("Failed to save settings: {error}"), None);
        }
        return;
    }

    if enabled && app.current_page > 0 && app.current_page % 2 != 0 {
        app.current_page -= 1;
    } else if !enabled {
        app.current_page = app.current_page.min(app.total_pages.saturating_sub(1));
    }

    app.image_view_mode.double_page_mode = enabled;
    app.config = config;
    app.image_view_mode.has_initialised_zoom = false;
    app.image_view_mode.texture_cache.clear();
}

pub(crate) fn set_reading_direction(app: &mut CBZViewerApp, right_to_left: bool) {
    if app.image_view_mode.right_to_left == right_to_left {
        return;
    }
    let mut config = app.config.clone();
    config.right_to_left = right_to_left;
    if let Err(error) = config.save() {
        if let Ok(mut logger) = app.ui_logger.lock() {
            logger.error(format!("Failed to save settings: {error}"), None);
        }
        return;
    }

    app.image_view_mode.right_to_left = right_to_left;
    app.config = config;
}
