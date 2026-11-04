//! Browses local folders and supported comic archives.

use crate::{
    CBZViewerApp,
    modes::grid::{
        GridLayout, move_grid_selection, selection_scroll_offset, show_grid_rows, update_grid_zoom,
    },
    prelude::*,
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
enum FolderEntry {
    Directory { path: PathBuf, name: String },
    Archive { path: PathBuf },
    ComicFolder { path: PathBuf },
}

#[derive(Clone)]
pub(crate) struct FolderBrowserMode {
    current_dir: PathBuf,
    path_text: String,
    entries: Vec<FolderEntry>,
    error: Option<String>,
    selected_entry: usize,
}

impl FolderBrowserMode {
    pub(crate) fn new(initial_directory: Option<&Path>) -> Self {
        let mut browser = Self {
            current_dir: PathBuf::new(),
            path_text: String::new(),
            entries: Vec::new(),
            error: None,
            selected_entry: 0,
        };
        if let Some(path) = initial_directory
            && browser.set_directory(path.to_path_buf())
        {
            return browser;
        }
        match std::env::current_dir() {
            Ok(path) => {
                browser.set_directory(path);
            }
            Err(error) => {
                browser.error = Some(format!("Could not find the current directory: {error}"))
            }
        }
        browser
    }

    fn set_directory(&mut self, path: PathBuf) -> bool {
        match scan_directory(&path) {
            Ok(entries) => {
                self.current_dir = path;
                self.path_text = self.current_dir.to_string_lossy().into_owned();
                self.entries = entries;
                self.selected_entry = 0;
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    fn path_from_text(&self) -> Result<PathBuf, String> {
        let path = PathBuf::from(self.path_text.trim());
        if path.as_os_str().is_empty() {
            Err("Enter a directory path.".to_string())
        } else {
            Ok(path)
        }
    }
}

fn scan_directory(path: &Path) -> Result<Vec<FolderEntry>, String> {
    let directory_entries = std::fs::read_dir(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let extensions = crate::comic_exts!();
    let mut entries = Vec::new();

    for entry in directory_entries {
        let entry = entry.map_err(|error| format!("Could not read a directory entry: {error}"))?;
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Could not inspect {}: {error}", entry.path().display()))?;
        if metadata.is_dir() {
            let child_path = entry.path();
            match classify_directory(&child_path)? {
                DirectoryKind::Traversable => entries.push(FolderEntry::Directory {
                    path: child_path,
                    name: entry.file_name().to_string_lossy().into_owned(),
                }),
                DirectoryKind::ImagesOnly => {
                    entries.push(FolderEntry::ComicFolder { path: child_path })
                }
                DirectoryKind::Empty => {}
            }
        } else if metadata.is_file() && is_comic_archive(&entry.path(), &extensions) {
            entries.push(FolderEntry::Archive { path: entry.path() });
        }
    }

    entries.sort_by_key(|entry| match entry {
        FolderEntry::Directory { name, .. } => format!("0-{}", name.to_lowercase()),
        FolderEntry::Archive { path } | FolderEntry::ComicFolder { path } => format!(
            "1-{}",
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        ),
    });
    Ok(entries)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DirectoryKind {
    Traversable,
    ImagesOnly,
    Empty,
}

fn classify_directory(path: &Path) -> Result<DirectoryKind, String> {
    let extensions = crate::comic_exts!();
    let mut has_subdirectory = false;
    let mut has_comic = false;
    let mut has_image = false;

    for entry in std::fs::read_dir(path)
        .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?
    {
        let entry = entry.map_err(|error| format!("Could not inspect a folder entry: {error}"))?;
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Could not inspect {}: {error}", entry.path().display()))?;
        if metadata.is_dir() {
            has_subdirectory = true;
        } else if metadata.is_file() {
            if is_comic_archive(&entry.path(), &extensions) {
                has_comic = true;
            } else if is_image(&entry.path()) {
                has_image = true;
            }
        }
    }

    if has_subdirectory || has_comic {
        Ok(DirectoryKind::Traversable)
    } else if has_image {
        Ok(DirectoryKind::ImagesOnly)
    } else {
        Ok(DirectoryKind::Empty)
    }
}

fn is_comic_archive(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|supported| extension.eq_ignore_ascii_case(supported))
        })
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["jpg", "jpeg", "png", "gif", "bmp", "webp"]
                .iter()
                .any(|supported| extension.eq_ignore_ascii_case(supported))
        })
}

impl CBZViewerApp {
    pub(crate) fn persist_folder_browser_directory(&mut self) {
        let path = self
            .folder_browser
            .current_dir
            .to_string_lossy()
            .into_owned();
        if self.config.last_folder_directory.as_deref() == Some(path.as_str()) {
            return;
        }

        let previous = self.config.last_folder_directory.replace(path);
        if let Err(error) = self.config.save() {
            self.config.last_folder_directory = previous;
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.error(
                    format!("Could not save folder browser location: {error}"),
                    None,
                );
            }
        }
    }

    fn navigate_folder_browser_to(&mut self, path: PathBuf) {
        if self.folder_browser.set_directory(path) {
            self.persist_folder_browser_directory();
        }
    }

    pub(crate) fn display_folder_browser(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let row_width = ui.available_width();
            let spacing = ui.spacing().item_spacing.x;
            let path_width = (row_width - 32.0 - 52.0 - spacing * 2.0).max(0.0);
            ui.horizontal(|ui| {
                let can_go_up = self.folder_browser.current_dir.parent().is_some();
                if ui
                    .add_enabled_ui(can_go_up, |ui| {
                        ui.add_sized([32.0, 28.0], egui::Button::new("\u{f062}"))
                    })
                    .inner
                    .on_hover_text("Go to parent folder")
                    .clicked()
                    && let Some(parent) = self.folder_browser.current_dir.parent()
                {
                    self.navigate_folder_browser_to(parent.to_path_buf());
                }

                let path_response = ui.add_sized(
                    [path_width, 28.0],
                    egui::TextEdit::singleline(&mut self.folder_browser.path_text)
                        .hint_text("Directory path"),
                );
                let submit_path = path_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui
                    .add_sized([52.0, 28.0], egui::Button::new("Go"))
                    .clicked()
                    || submit_path
                {
                    match self.folder_browser.path_from_text() {
                        Ok(path) => self.navigate_folder_browser_to(path),
                        Err(error) => self.folder_browser.error = Some(error),
                    }
                }
            });

            if let Some(error) = &self.folder_browser.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();

            let entries = self.folder_browser.entries.clone();
            let mut requested_directory = None;
            let mut requested_comic = None;
            ui.label(self.folder_browser.current_dir.display().to_string());

            let (zoom, zoom_changed) = update_grid_zoom(ctx);
            let layout = GridLayout::new(ui.available_width(), zoom);
            let mut selected = self
                .folder_browser
                .selected_entry
                .min(entries.len().saturating_sub(1));
            let previous_selection = selected;
            if !ctx.wants_keyboard_input() {
                let (left, right, up, down, enter, back, escape) = ctx.input(|input| {
                    (
                        input.key_pressed(egui::Key::ArrowLeft),
                        input.key_pressed(egui::Key::ArrowRight),
                        input.key_pressed(egui::Key::ArrowUp),
                        input.key_pressed(egui::Key::ArrowDown),
                        input.key_pressed(egui::Key::Enter),
                        input.key_pressed(egui::Key::Backspace),
                        input.key_pressed(egui::Key::Escape),
                    )
                });
                selected = move_grid_selection(
                    selected,
                    entries.len(),
                    layout.columns,
                    left,
                    right,
                    up,
                    down,
                    false,
                );
                if enter && let Some(entry) = entries.get(selected) {
                    match entry {
                        FolderEntry::Directory { path, .. } => {
                            requested_directory = Some(path.clone())
                        }
                        FolderEntry::Archive { path } | FolderEntry::ComicFolder { path } => {
                            requested_comic = Some(path.clone())
                        }
                    }
                }
                if back && let Some(parent) = self.folder_browser.current_dir.parent() {
                    requested_directory = Some(parent.to_path_buf());
                }
                if escape {
                    if let Some(parent) = self.folder_browser.current_dir.parent() {
                        requested_directory = Some(parent.to_path_buf());
                    } else {
                        self.mode = crate::modes::ReaderMode::Home;
                    }
                }
            }
            self.folder_browser.selected_entry = selected;
            if entries.is_empty() {
                ui.add_space(12.0);
                ui.label("No subfolders or comics in this directory.");
            }

            let scroll_offset = (selected != previous_selection || zoom_changed)
                .then(|| selection_scroll_offset(selected, &layout, ui.available_height()));
            let pointer_moved = ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            show_grid_rows(
                ui,
                entries.len(),
                &layout,
                "folder_browser_grid",
                false,
                scroll_offset,
                |ui, index, rect| {
                    let entry = &entries[index];
                    let is_selected = index == self.folder_browser.selected_entry;
                    match entry {
                        FolderEntry::Directory { path, name } => {
                            let response = draw_folder_tile(ui, path, name, rect, is_selected);
                            if pointer_moved && response.hovered() {
                                self.folder_browser.selected_entry = index;
                            }
                            if response.clicked() {
                                self.folder_browser.selected_entry = index;
                            }
                            if response.double_clicked() {
                                requested_directory = Some(path.clone());
                            }
                        }
                        FolderEntry::Archive { path } | FolderEntry::ComicFolder { path } => {
                            self.ensure_recent_cover(path, ctx);
                            if pointer_moved && ui.rect_contains_pointer(rect) {
                                self.folder_browser.selected_entry = index;
                            }
                            if self.draw_recent_grid_tile(ui, path, ctx, rect, is_selected) {
                                self.folder_browser.selected_entry = index;
                                requested_comic = Some(path.clone());
                            }
                        }
                    }
                },
            );

            if let Some(path) = requested_directory {
                self.navigate_folder_browser_to(path);
            }
            if let Some(path) = requested_comic {
                self.new_page = Some(path);
            }
        });
    }
}

fn draw_folder_tile(
    ui: &mut egui::Ui,
    path: &Path,
    name: &str,
    rect: egui::Rect,
    selected: bool,
) -> egui::Response {
    let fill = if selected {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().widgets.noninteractive.bg_fill
    };
    let outline = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    ui.painter().rect_stroke(
        rect,
        5.0,
        egui::Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, outline),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.center().y - 8.0),
        egui::Align2::CENTER_CENTER,
        "\u{f07b}",
        egui::FontId::proportional((rect.width() * 0.38).clamp(36.0, 76.0)),
        ui.visuals().text_color(),
    );
    ui.painter().with_clip_rect(rect.shrink(6.0)).text(
        egui::pos2(rect.center().x, rect.max.y - 6.0),
        egui::Align2::CENTER_BOTTOM,
        name,
        egui::FontId::proportional(14.0),
        ui.visuals().text_color(),
    );
    ui.interact(
        rect,
        egui::Id::new(("folder_browser_directory", path)),
        egui::Sense::click(),
    )
    .on_hover_text(format!("Open folder {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{FolderBrowserMode, FolderEntry, scan_directory};
    use crate::modes::grid::{grid_item_order, move_grid_selection};

    #[test]
    fn directory_scan_lists_subfolders_and_only_enabled_archive_types() {
        let directory = tempfile::tempdir().unwrap();
        let chapter = directory.path().join("chapter");
        std::fs::create_dir(&chapter).unwrap();
        std::fs::write(chapter.join("chapter.cbz"), []).unwrap();
        std::fs::write(directory.path().join("comic.CBZ"), []).unwrap();
        std::fs::write(directory.path().join("notes.txt"), []).unwrap();

        let entries = scan_directory(directory.path()).unwrap();

        assert!(matches!(
            entries.first(),
            Some(FolderEntry::Directory { name, .. }) if name == "chapter"
        ));
        assert!(matches!(
            entries.get(1),
            Some(FolderEntry::Archive { path }) if path.file_name().unwrap() == "comic.CBZ"
        ));
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn image_only_directory_is_a_comic_but_archive_folder_is_traversable() {
        let directory = tempfile::tempdir().unwrap();
        let image_comic = directory.path().join("image comic");
        std::fs::create_dir(&image_comic).unwrap();
        std::fs::write(image_comic.join("001.png"), []).unwrap();
        let archive_comic = directory.path().join("archive comic");
        std::fs::create_dir(&archive_comic).unwrap();
        std::fs::write(archive_comic.join("comic.cbz"), []).unwrap();
        let empty = directory.path().join("empty");
        std::fs::create_dir(&empty).unwrap();

        let entries = scan_directory(directory.path()).unwrap();

        assert!(entries.iter().any(
            |entry| matches!(entry, FolderEntry::ComicFolder { path } if path == &image_comic)
        ));
        assert!(entries.iter().any(
            |entry| matches!(entry, FolderEntry::Directory { path, .. } if path == &archive_comic)
        ));
        assert!(!entries.iter().any(|entry| matches!(
            entry,
            FolderEntry::Directory { path, .. } | FolderEntry::ComicFolder { path }
                if path == &empty
        )));
    }

    #[test]
    fn folder_selection_uses_left_to_right_shared_grid_navigation() {
        assert_eq!(
            move_grid_selection(0, 10, 5, false, true, false, false, false),
            1
        );
        assert_eq!(
            move_grid_selection(0, 10, 5, true, false, false, false, false),
            0
        );
        assert_eq!(
            move_grid_selection(2, 10, 5, false, false, false, true, false),
            7
        );
        assert_eq!(
            move_grid_selection(9, 10, 5, false, true, false, false, false),
            9
        );
    }

    #[test]
    fn folder_grid_uses_left_to_right_order() {
        assert_eq!(grid_item_order(0, 5, false), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn browser_restores_a_valid_initial_directory() {
        let directory = tempfile::tempdir().unwrap();
        let browser = FolderBrowserMode::new(Some(directory.path()));

        assert_eq!(browser.current_dir, directory.path());
        assert_eq!(browser.path_text, directory.path().to_string_lossy());
    }
}
