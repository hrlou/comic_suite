//! File, view, tools, and help menus.

use crate::{modes::ReaderMode, prelude::*};

pub fn ui_file(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("File", |ui| {
        if ui.button("Open Comic...").clicked() {
            app.on_open_comic = true;
            ui.close();
        }
        if ui.button("Open Image Folder...").clicked() {
            app.on_open_folder = true;
            ui.close();
        }
        ui.separator();
        if ui.button("Create Comic...").clicked() {
            app.on_new_comic = true;
            ui.close();
        }
        ui.separator();
        let has_comic = app.archive_path.is_some();
        if app.mode == ReaderMode::ComicEditor
            && ui
                .add_enabled(
                    app.can_save_editor_changes(),
                    egui::Button::new("Save Changes").shortcut_text(
                        app.config
                            .controls
                            .binding(crate::controls::ControlAction::SavePage)
                            .label(ui.ctx()),
                    ),
                )
                .clicked()
        {
            app.manifest_editor_state.request_save();
            ui.close();
        }
        if ui
            .add_enabled(
                app.can_save_current_page(),
                if matches!(app.mode, ReaderMode::ImageView | ReaderMode::ThumbnailGrid) {
                    egui::Button::new("Save Current Page...").shortcut_text(
                        app.config
                            .controls
                            .binding(crate::controls::ControlAction::SavePage)
                            .label(ui.ctx()),
                    )
                } else {
                    egui::Button::new("Save Current Page...")
                },
            )
            .clicked()
        {
            app.on_save_image = true;
            ui.close();
        }
        if ui
            .add_enabled(
                app.can_export_comic(),
                egui::Button::new("Export Comic...").shortcut_text(
                    app.config.controls.binding(crate::controls::ControlAction::SaveComic).label(ui.ctx()),
                ),
            )
            .clicked()
        {
            app.on_save_comic = true;
            ui.close();
        }
        if ui
            .add_enabled(
                app.can_move_comic(),
                egui::Button::new("Move Comic...").shortcut_text(
                    app.config.controls.binding(crate::controls::ControlAction::MoveComic).label(ui.ctx()),
                ),
            )
            .on_hover_text("Move an archive to another folder. Save editor changes first; image folders cannot be moved.")
            .clicked()
        {
            app.on_move_comic = true;
            ui.close();
        }
        if ui
            .add_enabled(has_comic, egui::Button::new("Reload Comic"))
            .clicked()
        {
            if let Some(path) = app.archive_path.clone() {
                app.new_page = Some(path);
            }
            ui.close();
        }
        ui.separator();
        if ui.button("Quit").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    });
}

pub fn ui_view(app: &mut CBZViewerApp, ui: &mut Ui) {
    use crate::controls::ControlAction;
    ui.menu_button("View", |ui| {
        if ui
            .add(
                egui::Button::new("Home")
                    .shortcut_text(
                        app.config
                            .controls
                            .binding(ControlAction::Home)
                            .label(ui.ctx()),
                    )
                    .selected(app.mode == ReaderMode::Home),
            )
            .clicked()
        {
            app.mode = ReaderMode::Home;
            ui.close();
        }
        if ui
            .add(
                egui::Button::new("Browse Folders")
                    .shortcut_text(
                        app.config
                            .controls
                            .binding(ControlAction::Browse)
                            .label(ui.ctx()),
                    )
                    .selected(app.mode == ReaderMode::FolderBrowser),
            )
            .clicked()
        {
            app.mode = ReaderMode::FolderBrowser;
            ui.close();
        }
        ui.separator();
        let has_comic = app.archive_path.is_some();
        if ui
            .add_enabled(
                has_comic,
                egui::Button::new("Image View")
                    .shortcut_text(
                        app.config
                            .controls
                            .binding(ControlAction::Reader)
                            .label(ui.ctx()),
                    )
                    .selected(app.mode == ReaderMode::ImageView),
            )
            .clicked()
        {
            app.mode = ReaderMode::ImageView;
            ui.close();
        }
        if ui
            .add_enabled(
                has_comic,
                egui::Button::new("Thumbnail Grid")
                    .shortcut_text(
                        app.config
                            .controls
                            .binding(crate::controls::ControlAction::Thumbnails)
                            .label(ui.ctx()),
                    )
                    .selected(app.mode == ReaderMode::ThumbnailGrid),
            )
            .clicked()
        {
            app.mode = ReaderMode::ThumbnailGrid;
            ui.close();
        }
        ui.separator();
        let mut double_page = app.image_view_mode.double_page_mode;
        if ui
            .add_enabled(
                has_comic,
                egui::Checkbox::new(&mut double_page, "Dual-page layout"),
            )
            .changed()
        {
            crate::ui::toolbar::set_double_page_mode(app, double_page);
        }
        let mut right_to_left = app.image_view_mode.right_to_left;
        if ui
            .add_enabled(
                has_comic,
                egui::Checkbox::new(&mut right_to_left, "Right-to-left reading"),
            )
            .changed()
        {
            crate::ui::toolbar::set_reading_direction(app, right_to_left);
        }
        ui.separator();
        if ui
            .add_enabled(
                has_comic,
                egui::Button::new(if app.slideshow_mode {
                    "Stop Slideshow"
                } else {
                    "Start Slideshow"
                }),
            )
            .clicked()
        {
            app.slideshow_mode = !app.slideshow_mode;
            ui.close();
        }
        if ui.button("Slideshow Interval...").clicked() {
            app.show_slideshow_interval_popup = true;
            ui.close();
        }
    });
}

pub fn ui_tools(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("Tools", |ui| {
        let bookmarked = app.archive_path.as_ref().is_some_and(|path| {
            app.config
                .bookmarks
                .iter()
                .any(|bookmark| bookmark == path.to_string_lossy().as_ref())
        });
        if ui
            .add_enabled(
                app.archive_path.is_some(),
                egui::Button::new(bookmark_menu_label(
                    bookmarked,
                    if app.config.highlight_color.is_some()
                        || app.config.appearance == crate::config::Appearance::Custom
                    {
                        crate::config::selection_highlight_color(ui.ctx())
                    } else if ui.visuals().dark_mode {
                        egui::Color32::LIGHT_BLUE
                    } else {
                        egui::Color32::from_rgb(0, 100, 200)
                    },
                )),
            )
            .clicked()
        {
            if let Some(path) = app.archive_path.as_ref() {
                crate::modes::home_mode::toggle_bookmark(
                    &mut app.config,
                    path,
                    app.ui_logger.clone(),
                );
            }
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                app.archive_path.is_some(),
                egui::Button::new("Edit Comic").shortcut_text(
                    app.config
                        .controls
                        .binding(crate::controls::ControlAction::Editor)
                        .label(ui.ctx()),
                ),
            )
            .clicked()
        {
            app.mode = ReaderMode::ComicEditor;
            ui.close();
        }
        ui.separator();
        if ui.button("Message Log...").clicked() {
            app.show_message_log = true;
            ui.close();
        }
        if ui.button("Diagnostics...").clicked() {
            app.show_diagnostics = true;
            ui.close();
        }
    });
}

fn bookmark_menu_label(bookmarked: bool, highlight: egui::Color32) -> egui::RichText {
    if bookmarked {
        egui::RichText::new("★ Remove Bookmark").color(highlight)
    } else {
        egui::RichText::new("☆ Bookmark Comic")
    }
}

pub fn ui_help(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("Help", |ui| {
        if ui.button("About Comic Reader").clicked() {
            app.show_about = true;
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::bookmark_menu_label;
    use egui::{Color32, RichText};

    #[test]
    fn bookmark_menu_label_shows_state_and_theme_appropriate_color() {
        for color in [Color32::LIGHT_BLUE, Color32::from_rgb(0, 100, 200)] {
            assert_eq!(
                bookmark_menu_label(false, color),
                RichText::new("☆ Bookmark Comic")
            );
        }
        assert_eq!(
            bookmark_menu_label(true, Color32::LIGHT_BLUE),
            RichText::new("★ Remove Bookmark").color(Color32::LIGHT_BLUE)
        );
        assert_eq!(
            bookmark_menu_label(true, Color32::from_rgb(0, 100, 200)),
            RichText::new("★ Remove Bookmark").color(Color32::from_rgb(0, 100, 200))
        );
    }
}
