//! Browses local folders and supported comic archives.

use super::CBZViewerApp;
use crate::prelude::*;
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
    pub(super) fn persist_folder_browser_directory(&mut self) {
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
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(self.folder_browser.current_dir.display().to_string());
                    let spacing = ui.spacing().item_spacing.x;
                    let columns = ((ui.available_width() + spacing) / (232.0 + spacing))
                        .floor()
                        .max(1.0) as usize;
                    let right_to_left = self.config.right_to_left;
                    let mut selected = self.folder_browser.selected_entry;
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
                        selected = move_folder_selection(
                            selected,
                            entries.len(),
                            columns,
                            left,
                            right,
                            up,
                            down,
                            right_to_left,
                        );
                        if enter && let Some(entry) = entries.get(selected) {
                            match entry {
                                FolderEntry::Directory { path, .. } => {
                                    requested_directory = Some(path.clone())
                                }
                                FolderEntry::Archive { path }
                                | FolderEntry::ComicFolder { path } => {
                                    requested_comic = Some(path.clone())
                                }
                            }
                        }
                        if back && let Some(parent) = self.folder_browser.current_dir.parent() {
                            requested_directory = Some(parent.to_path_buf());
                        }
                        if escape {
                            self.mode = crate::modes::ReaderMode::Home;
                        }
                    }

                    let display_order = folder_grid_order(entries.len(), columns, right_to_left);
                    self.folder_browser.selected_entry = selected;
                    if entries.is_empty() {
                        ui.add_space(12.0);
                        ui.label("No subfolders or comics in this directory.");
                    }

                    ui.horizontal_wrapped(|ui| {
                        for index in display_order {
                            let entry = &entries[index];
                            let selected = index == self.folder_browser.selected_entry;
                            match entry {
                                FolderEntry::Directory { path, name } => {
                                    let response = draw_folder_card(ui, path, name, selected);
                                    if response.clicked() {
                                        self.folder_browser.selected_entry = index;
                                    }
                                    if response.double_clicked() {
                                        requested_directory = Some(path.clone());
                                    }
                                }
                                FolderEntry::Archive { path }
                                | FolderEntry::ComicFolder { path } => {
                                    self.ensure_recent_cover(path, ctx);
                                    if self.draw_recent_card(ui, path, ctx, selected) {
                                        requested_comic = Some(path.clone());
                                    }
                                }
                            }
                            ui.add_space(12.0);
                        }
                    });
                });

            if let Some(path) = requested_directory {
                self.navigate_folder_browser_to(path);
            }
            if let Some(path) = requested_comic {
                self.new_page = Some(path);
            }
        });
    }
}

fn move_folder_selection(
    selected: usize,
    count: usize,
    columns: usize,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    right_to_left: bool,
) -> usize {
    if count == 0 {
        return 0;
    }

    let columns = columns.max(1);
    let selected = selected.min(count - 1);
    let (previous, next) = if right_to_left {
        (right, left)
    } else {
        (left, right)
    };

    if previous {
        selected.saturating_sub(1)
    } else if next {
        selected.saturating_add(1).min(count - 1)
    } else if up {
        selected.saturating_sub(columns)
    } else if down {
        selected.saturating_add(columns).min(count - 1)
    } else {
        selected
    }
}

fn folder_grid_order(count: usize, columns: usize, right_to_left: bool) -> Vec<usize> {
    let columns = columns.max(1);
    let mut order = Vec::with_capacity(count);
    for row_start in (0..count).step_by(columns) {
        let row_end = (row_start + columns).min(count);
        if right_to_left {
            order.extend((row_start..row_end).rev());
        } else {
            order.extend(row_start..row_end);
        }
    }
    order
}

fn draw_folder_card(ui: &mut egui::Ui, path: &Path, name: &str, selected: bool) -> egui::Response {
    let card_size = egui::vec2(220.0, 258.0);
    let card = ui.allocate_ui_with_layout(
        card_size,
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            egui::Frame::group(ui.style())
                .fill(if selected {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().widgets.noninteractive.bg_fill
                })
                .show(ui, |ui| {
                    ui.set_min_size(card_size - ui.spacing().item_spacing);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(188.0, 174.0),
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("\u{f07b}")
                                        .font(egui::FontId::proportional(76.0)),
                                );
                            },
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(egui::RichText::new(name).strong())
                                .truncate()
                                .wrap_mode(egui::TextWrapMode::Truncate),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(path.display().to_string()).small(),
                            )
                            .truncate()
                            .wrap_mode(egui::TextWrapMode::Truncate),
                        );
                    });
                });
        },
    );
    ui.interact(
        card.response.rect,
        egui::Id::new(("folder_browser_directory", path)),
        egui::Sense::click(),
    )
    .on_hover_text(format!("Open folder {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{
        FolderBrowserMode, FolderEntry, folder_grid_order, move_folder_selection, scan_directory,
    };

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
    fn folder_selection_moves_by_columns_and_reverses_horizontal_keys_for_rtl() {
        assert_eq!(
            move_folder_selection(0, 10, 5, false, true, false, false, false),
            1
        );
        assert_eq!(
            move_folder_selection(0, 10, 5, true, false, false, false, true),
            1
        );
        assert_eq!(
            move_folder_selection(2, 10, 5, false, false, false, true, false),
            7
        );
        assert_eq!(
            move_folder_selection(9, 10, 5, false, true, false, false, false),
            9
        );
    }

    #[test]
    fn right_to_left_grid_order_reverses_items_within_each_row() {
        assert_eq!(
            folder_grid_order(10, 5, true),
            vec![4, 3, 2, 1, 0, 9, 8, 7, 6, 5]
        );
        assert_eq!(folder_grid_order(7, 5, false), vec![0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn browser_restores_a_valid_initial_directory() {
        let directory = tempfile::tempdir().unwrap();
        let browser = FolderBrowserMode::new(Some(directory.path()));

        assert_eq!(browser.current_dir, directory.path());
        assert_eq!(browser.path_text, directory.path().to_string_lossy());
    }
}
