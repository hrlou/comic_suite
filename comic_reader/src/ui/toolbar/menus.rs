//! File, edit, and diagnostic menu actions.

use crate::prelude::*;

pub fn ui_file(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("File", |ui| {
        ui.menu_button("Open", |ui| {
            if ui.button("Comic").clicked() {
                app.on_open_comic = true;
                ui.close_menu();
            }
            if ui.button("Folder").clicked() {
                app.on_open_folder = true;
                ui.close_menu();
            }
        });
        if ui.button("Create Comic...").clicked() {
            app.on_new_comic = true;
            ui.close_menu();
        }
        if ui
            .add(egui::Button::new("Save Image...").shortcut_text("Ctrl+S"))
            .clicked()
        {
            app.on_save_image = true;
            ui.close_menu();
        }
        if ui.button("Export...").clicked() {
            app.on_save_comic = true;
            ui.close_menu();
        }
        if ui.button("Reload...").clicked() {
            if let Some(path) = app.archive_path.clone() {
                app.new_page = Some(path);
            } else if let Ok(mut logger) = app.ui_logger.lock() {
                logger.warn("Failed to reload", None);
            }
            ui.close_menu();
        }
    });
}

pub fn ui_edit(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("Edit", |ui| {
        if ui.button("Edit Manifest...").clicked() {
            app.show_manifest_editor = true;
            ui.close_menu();
        }
        if ui.button("Settings...").clicked() {
            app.show_settings = true;
            ui.close_menu();
        }
    });
}

pub fn ui_debug(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.menu_button("Debug", |ui| {
        if ui.button("Show Debug Info...").clicked() {
            app.show_debug_menu = true;
            ui.close_menu();
        }
    });
}
