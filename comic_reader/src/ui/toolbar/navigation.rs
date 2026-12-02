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
        if let Some(path) = app.archive_path.as_ref() {
            let bookmarked = app
                .config
                .bookmarks
                .iter()
                .any(|bookmark| bookmark == path.to_string_lossy().as_ref());
            if ui
                .selectable_label(bookmarked, "\u{f005}")
                .on_hover_text(if bookmarked {
                    "Remove comic bookmark"
                } else {
                    "Bookmark this comic"
                })
                .clicked()
            {
                crate::modes::home_mode::toggle_bookmark(
                    &mut app.config,
                    path,
                    app.ui_logger.clone(),
                );
            }
        }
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
    });
}

pub(crate) fn set_double_page_mode(app: &mut CBZViewerApp, enabled: bool) {
    if app.image_view_mode.double_page_mode == enabled {
        return;
    }

    app.image_view_mode.double_page_mode = enabled;
    if enabled {
        app.current_page = app.image_view_mode.spread_start(app.current_page);
    }
    app.image_view_mode.on_page_changed();
}

pub(crate) fn set_reading_direction(app: &mut CBZViewerApp, right_to_left: bool) {
    if app.image_view_mode.right_to_left == right_to_left {
        return;
    }
    app.image_view_mode.right_to_left = right_to_left;
}

#[cfg(test)]
mod tests {
    use super::set_reading_direction;
    use crate::CBZViewerApp;

    #[test]
    fn manual_reading_direction_does_not_change_the_default_preference() {
        let mut app = CBZViewerApp::default();
        app.config.right_to_left = false;

        set_reading_direction(&mut app, true);

        assert!(app.image_view_mode.right_to_left);
        assert!(!app.config.right_to_left);
    }
}
