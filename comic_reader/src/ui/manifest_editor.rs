//! Full-page editor for comic metadata, reading preferences, page order, and notes.

use crate::prelude::*;
use std::collections::{HashMap, HashSet};

pub struct ManifestEditorState {
    draft: Option<Manifest>,
    selected_page: Option<String>,
    rename_source: Option<String>,
    rename_input: String,
    rename_error: Option<String>,
    comic_rename_editing: bool,
    comic_rename_input: String,
    page_filter: String,
    url_dialog: Option<PageUrlAction>,
    url_input: String,
    url_error: Option<String>,
    conversion_confirmation: bool,
    delete_confirmation: Option<String>,
    dirty: bool,
    save_requested: bool,
    exit_confirmation: bool,
    manifest_text_editor_open: bool,
    manifest_text: String,
    manifest_text_error: Option<String>,
    previews: Arc<Mutex<LruCache<String, Result<Arc<DynamicImage>, String>>>>,
    loading_previews: Arc<Mutex<HashSet<String>>>,
    preview_semaphore: Arc<tokio::sync::Semaphore>,
    preview_textures: HashMap<String, TextureHandle>,
    staged_assets: Vec<String>,
    pending_deleted_pages: Vec<String>,
    pending_removed_assets: Vec<String>,
    dropped_files: Vec<egui::DroppedFileHandle>,
    drop_errors: Vec<String>,
    next_page_sync: Instant,
    // No button click guard needed
}

impl Default for ManifestEditorState {
    fn default() -> Self {
        Self {
            draft: None,
            selected_page: None,
            rename_source: None,
            rename_input: String::new(),
            rename_error: None,
            comic_rename_editing: false,
            comic_rename_input: String::new(),
            page_filter: String::new(),
            url_dialog: None,
            url_input: String::new(),
            url_error: None,
            conversion_confirmation: false,
            delete_confirmation: None,
            dirty: false,
            save_requested: false,
            exit_confirmation: false,
            manifest_text_editor_open: false,
            manifest_text: String::new(),
            manifest_text_error: None,
            previews: Arc::new(Mutex::new(LruCache::new(NonZeroUsize::new(256).unwrap()))),
            loading_previews: Arc::new(Mutex::new(HashSet::new())),
            preview_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            preview_textures: HashMap::new(),
            staged_assets: Vec::new(),
            pending_deleted_pages: Vec::new(),
            pending_removed_assets: Vec::new(),
            dropped_files: Vec::new(),
            drop_errors: Vec::new(),
            next_page_sync: Instant::now(),
            // No button click guard needed
        }
    }
}

pub enum ManifestEditorAction {
    Continue,
    Saved,
    SavedAndExit,
    Inspect(String, Option<String>),
    Rename(String),
    Convert,
    Exit,
}

#[derive(Clone, Copy)]
enum PageUrlAction {
    DownloadIntoComic,
    KeepRemote,
}

#[derive(Clone, Copy)]
enum AddPageAction {
    LocalImages,
    DownloadImage,
    RemotePage,
}

impl AddPageAction {
    fn label(self) -> &'static str {
        match self {
            Self::LocalImages => "Add images",
            Self::DownloadImage => "Download image from URL",
            Self::RemotePage => "Add remote page",
        }
    }

    fn url_action(self) -> Option<PageUrlAction> {
        match self {
            Self::LocalImages => None,
            Self::DownloadImage => Some(PageUrlAction::DownloadIntoComic),
            Self::RemotePage => Some(PageUrlAction::KeepRemote),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageEditAction {
    Inspect,
    MoveUp,
    MoveDown,
    ToggleStitch,
    Delete,
}

impl ManifestEditorState {
    #[cfg(test)]
    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    #[cfg(test)]
    pub(crate) fn has_save_request(&self) -> bool {
        self.save_requested
    }

    pub(crate) fn has_open_dialog(&self) -> bool {
        self.exit_confirmation
            || self.delete_confirmation.is_some()
            || self.conversion_confirmation
            || self.url_dialog.is_some()
            || self.manifest_text_editor_open
    }

    pub(crate) fn has_unsaved_changes(&self) -> bool {
        self.dirty
    }

    #[cfg(test)]
    pub(crate) fn mark_dirty_for_test(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn confirm_navigation(&mut self) {
        self.exit_confirmation = true;
    }

    pub(crate) fn queue_dropped_files(
        &mut self,
        files: impl IntoIterator<Item = egui::DroppedFileHandle>,
    ) {
        self.dropped_files.extend(files);
    }

    pub(crate) fn request_save(&mut self) {
        self.save_requested = true;
    }

    pub fn discard(&mut self) {
        self.draft = None;
        self.selected_page = None;
        self.rename_source = None;
        self.rename_input.clear();
        self.rename_error = None;
        self.comic_rename_editing = false;
        self.comic_rename_input.clear();
        self.url_dialog = None;
        self.url_error = None;
        self.conversion_confirmation = false;
        self.exit_confirmation = false;
        self.delete_confirmation = None;
        self.manifest_text_editor_open = false;
        self.manifest_text.clear();
        self.manifest_text_error = None;
        self.staged_assets.clear();
        self.pending_deleted_pages.clear();
        self.pending_removed_assets.clear();
        self.dropped_files.clear();
        self.drop_errors.clear();
        self.dirty = false;
        self.save_requested = false;
        self.next_page_sync = Instant::now();
        self.previews = Arc::new(Mutex::new(LruCache::new(NonZeroUsize::new(256).unwrap())));
        self.loading_previews = Arc::new(Mutex::new(HashSet::new()));
        self.preview_textures.clear();
    }
}

pub struct ManifestEditor<'a> {
    archive: &'a mut ImageArchive,
    preview_path: PathBuf,
    default_reading: ReadingSettings,
    effective_right_to_left: bool,
    auto_delete_source_after_conversion: bool,
    can_rename: bool,
    state: &'a mut ManifestEditorState,
}

impl<'a> ManifestEditor<'a> {
    pub fn new(
        archive: &'a mut ImageArchive,
        default_reading: ReadingSettings,
        effective_right_to_left: bool,
        auto_delete_source_after_conversion: bool,
        state: &'a mut ManifestEditorState,
    ) -> Self {
        let preview_path = archive.path.clone();
        Self {
            archive,
            preview_path,
            default_reading,
            effective_right_to_left,
            auto_delete_source_after_conversion,
            can_rename: true,
            state,
        }
    }

    pub(crate) fn set_can_rename(&mut self, can_rename: bool) {
        self.can_rename = can_rename;
    }

    pub async fn ui(&mut self, ui: &mut Ui) -> Result<ManifestEditorAction, AppError> {
        let delete_confirmation_was_open = self.state.delete_confirmation.is_some();
        let conversion_confirmation_was_open = self.state.conversion_confirmation;
        if self.state.draft.is_none() {
            let mut draft = self.archive.manifest.clone();
            let mut filenames = self.archive.backend.list_images();
            for page in &draft.pages {
                if crate::prelude::is_remote_source(&page.filename)
                    && !filenames.contains(&page.filename)
                {
                    filenames.push(page.filename.clone());
                }
            }
            filenames.retain(|filename| !self.state.pending_deleted_pages.contains(filename));
            let original_pages = draft.pages.clone();
            let original_stitches = draft.stitches.clone();
            draft.synchronize_pages(&filenames);
            self.state.selected_page = None;
            self.state.dirty = draft.pages != original_pages || draft.stitches != original_stitches;
            self.state.draft = Some(draft);
            self.state.next_page_sync = Instant::now() + Duration::from_secs(2);
        }
        let manifest = self.state.draft.as_mut().expect("draft initialized");
        let supports_advanced_editor = self.archive.supports_archive_assets();
        let reading_right_to_left = manifest
            .reading
            .and_then(|reading| reading.right_to_left)
            .unwrap_or(self.effective_right_to_left);
        if Instant::now() >= self.state.next_page_sync {
            let mut available_filenames = self.archive.backend.list_images();
            for page in &manifest.pages {
                if crate::prelude::is_remote_source(&page.filename)
                    && !available_filenames.contains(&page.filename)
                {
                    available_filenames.push(page.filename.clone());
                }
            }
            available_filenames
                .retain(|filename| !self.state.pending_deleted_pages.contains(filename));
            let original_pages = manifest.pages.clone();
            let original_stitches = manifest.stitches.clone();
            manifest.synchronize_pages(&available_filenames);
            self.state.dirty |=
                manifest.pages != original_pages || manifest.stitches != original_stitches;
            self.state.next_page_sync = Instant::now() + Duration::from_secs(2);
        }
        let mut saved = std::mem::take(&mut self.state.save_requested) && self.state.dirty;
        let mut discard = false;
        let mut exit = false;
        let mut exit_after_save = false;
        let mut open_manifest_text_editor = false;
        let mut request_local_page_picker = false;
        let mut request_page_deletion = None;
        let mut url_submission = None;
        let mut store_locally_changes = Vec::new();
        let mut refresh_local_copy = None;
        let mut actions_changed = false;
        let mut conversion_requested = false;
        let mut inspect_page = None;
        let mut rename_page = None;
        let mut rename_comic = None;
        let can_rename = self.can_rename && self.archive.path.is_file() && !self.state.dirty;

        ui.horizontal(|ui| {
            ui.heading("Edit Comic");
            ui.add_space(12.0);
            ui.label(format!("{} pages", manifest.pages.len()));
            if self.state.dirty {
                ui.label(egui::RichText::new("Unsaved changes").color(ui.visuals().warn_fg_color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Back to Reader").clicked() {
                    if self.state.dirty {
                        self.state.exit_confirmation = true;
                    } else {
                        exit = true;
                    }
                }
                if ui
                    .add_enabled(self.state.dirty, egui::Button::new("Discard Changes"))
                    .clicked()
                {
                    discard = true;
                }
                if ui
                    .add_enabled(self.state.dirty, egui::Button::new("Save Changes"))
                    .clicked()
                {
                    saved = true;
                }
                if ui.button("Edit Manifest").clicked() {
                    open_manifest_text_editor = true;
                }
            });
        });
        if open_manifest_text_editor {
            self.state.manifest_text = toml::to_string_pretty(manifest).map_err(|error| {
                AppError::Serialization(format!("Could not serialize the comic manifest: {error}"))
            })?;
            self.state.manifest_text_error = None;
            self.state.manifest_text_editor_open = true;
        }
        ui.separator();

        if !self.state.drop_errors.is_empty() {
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    self.state.drop_errors.join("\n"),
                );
                if ui.button("Dismiss").clicked() {
                    self.state.drop_errors.clear();
                }
            });
        }

        egui::ScrollArea::vertical()
            .id_salt("comic_editor_content")
            .show(ui, |ui| {
                let mut changed = false;
                if !supports_advanced_editor {
                    egui::Frame::group(ui.style())
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            ui.visuals().warn_fg_color,
                        ))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("More editing controls in CBZ")
                                        .strong()
                                        .color(ui.visuals().warn_fg_color),
                                );
                                ui.label(
                                    "RAR and 7z support basic details and reading preferences. \
                                     Convert to CBZ for page sources, order, and per-page controls.",
                                );
                                if ui.button("Convert to CBZ").clicked() {
                                    self.state.conversion_confirmation = true;
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
                ui.columns(2, |columns| {
                    columns[0].group(|ui| {
                        ui.heading("Comic details");
                        if let Some(filename) = self.archive.path.file_name() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("File");
                                if self.state.comic_rename_editing {
                                    ui.add_enabled(
                                        can_rename,
                                        egui::TextEdit::singleline(&mut self.state.comic_rename_input)
                                            .desired_width(150.0),
                                    );
                                    if let Some(extension) = self.archive.path.extension() {
                                        ui.label(format!(".{}", extension.to_string_lossy()));
                                    }
                                    if ui
                                        .add_enabled(can_rename, egui::Button::new("Rename"))
                                        .on_hover_text("Rename the comic file")
                                        .clicked()
                                    {
                                        rename_comic = Some(self.state.comic_rename_input.clone());
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.state.comic_rename_editing = false;
                                    }
                                } else {
                                    ui.label(filename.to_string_lossy());
                                    if ui
                                        .add_enabled(
                                            can_rename,
                                            egui::Button::new("Rename file"),
                                        )
                                        .on_hover_text("Rename the comic file. Save or discard changes first.")
                                        .clicked()
                                    {
                                        self.state.comic_rename_input = self.archive.path.file_stem()
                                            .unwrap_or_default().to_string_lossy().into_owned();
                                        self.state.comic_rename_editing = true;
                                    }
                                }
                            });
                        }
                        changed |= edit_text(ui, "Title", &mut manifest.meta.title);
                        changed |= edit_text(ui, "Author", &mut manifest.meta.author);
                        changed |= edit_text(ui, "Series", &mut manifest.meta.series);
                        changed |= edit_text(ui, "Publisher", &mut manifest.meta.publisher);
                        changed |= edit_text(ui, "Issue", &mut manifest.meta.issue);
                        changed |= edit_text(ui, "Language", &mut manifest.meta.language);
                        ui.horizontal(|ui| {
                            ui.label("Volume");
                            let mut volume = manifest.meta.volume.unwrap_or_default();
                            if ui
                                .add(egui::DragValue::new(&mut volume).range(0..=9999))
                                .changed()
                            {
                                manifest.meta.volume = (volume != 0).then_some(volume);
                                changed = true;
                            }
                            ui.label("Year");
                            let mut year = manifest.meta.year.unwrap_or_default();
                            if ui
                                .add(egui::DragValue::new(&mut year).range(0..=9999))
                                .changed()
                            {
                                manifest.meta.year = (year != 0).then_some(year);
                                changed = true;
                            }
                        });
                    });
                    columns[1].group(|ui| {
                        ui.heading("Description & tags");
                        ui.label("Synopsis");
                        changed |= ui
                            .add(
                                egui::TextEdit::multiline(&mut manifest.meta.description)
                                    .desired_rows(5)
                                    .hint_text("A short summary of this comic"),
                            )
                            .changed();
                        changed |= edit_string_list(ui, "Genres", &mut manifest.meta.genres);
                        changed |= edit_string_list(ui, "Tags", &mut manifest.meta.tags);
                    });
                });

                ui.add_space(8.0);
                let custom_stitching_enabled = manifest.reading.is_some_and(|reading| {
                    reading.dual_page_mode && reading.spread_mode == SpreadMode::Custom
                });
                let page_filenames: Vec<String> = manifest
                    .pages
                    .iter()
                    .map(|page| page.filename.clone())
                    .collect();
                let custom_spreads = crate::modes::CustomSpreadLayout::from_manifest(
                    &page_filenames,
                    &manifest.stitches,
                );
                ui.group(|ui| {
                    ui.heading("Reading preferences");
                    let mut reading = manifest.reading.unwrap_or(self.default_reading);
                    changed |= checkbox_field(ui, "Dual-page mode", &mut reading.dual_page_mode, true);
                    ui.add_enabled_ui(reading.dual_page_mode, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Pairing");
                            changed |= ui
                                .radio_value(
                                    &mut reading.spread_mode,
                                    SpreadMode::Aligned,
                                    "Aligned",
                                )
                                .changed();
                            if supports_advanced_editor {
                                changed |= ui
                                    .radio_value(
                                        &mut reading.spread_mode,
                                        SpreadMode::Custom,
                                        "Custom",
                                    )
                                    .changed();
                            }
                        });
                        match reading.spread_mode {
                            SpreadMode::Aligned => {
                                changed |= ui
                                    .radio_value(
                                        &mut reading.spread_alignment,
                                        SpreadAlignment::Pages1And2,
                                        "Pages 1–2, 3–4 (odd to even)",
                                    )
                                    .changed();
                                changed |= ui
                                    .radio_value(
                                        &mut reading.spread_alignment,
                                        SpreadAlignment::Pages2And3,
                                        "Page 1 alone, then 2–3, 4–5 (even to odd)",
                                    )
                                    .changed();
                            }
                            SpreadMode::Custom => {
                                ui.label(if supports_advanced_editor {
                                    "Choose a page below to stitch it to the next page."
                                } else {
                                    "Custom stitching can be edited after converting to CBZ."
                                });
                            }
                        }
                    });
                    let direction_label = match reading.right_to_left {
                        None => "Application default",
                        Some(false) => "Left to right",
                        Some(true) => "Right to left",
                    };
                    egui::ComboBox::from_label("Reading direction")
                        .selected_text(direction_label)
                        .show_ui(ui, |ui| {
                            changed |= ui
                                .selectable_value(
                                    &mut reading.right_to_left,
                                    None,
                                    "Application default",
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut reading.right_to_left,
                                    Some(false),
                                    "Left to right",
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut reading.right_to_left,
                                    Some(true),
                                    "Right to left",
                                )
                                .changed();
                        });
                    manifest.reading = Some(reading);
                });

                ui.add_space(8.0);
                let mut add_page_action = None;
                let mut requested_page_action = None;
                let mut page_action_error = None;
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Pages");
                        ui.label(
                            if supports_advanced_editor {
                                "Select a card to edit it. Drag any card to reorder pages."
                            } else {
                                "Page details and page arrangement are available after conversion to CBZ."
                            },
                        );
                        if supports_advanced_editor {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.state.page_filter)
                                            .hint_text("Filter pages")
                                            .desired_width(180.0),
                                    );
                                },
                            );
                        }
                    });
                    if supports_advanced_editor {
                        add_page_action = draw_add_page_buttons(ui);
                        ui.small("Drop image files into the editor to add pages.");
                    }
                    ui.separator();

                    if supports_advanced_editor {
                    let filter = self.state.page_filter.to_lowercase();
                    let mut drop_move = None;
                    let visible_pages: Vec<usize> = manifest
                        .pages
                        .iter()
                        .enumerate()
                        .filter(|(_, page)| {
                            filter.is_empty()
                                || page.filename.to_lowercase().contains(&filter)
                                || page.title.to_lowercase().contains(&filter)
                                || page.note.to_lowercase().contains(&filter)
                        })
                        .map(|(index, _)| index)
                        .collect();
                    let card_size = egui::vec2(142.0, 190.0);
                    let grid_spacing = 8.0;
                    let mut visible_previews = HashSet::new();
                    let panel_height = ui.available_height().max(206.0);
                    let available_width = ui.available_width();
                    let page_list_width = if available_width >= 720.0 {
                        (available_width * 0.65).min(available_width - 320.0)
                    } else {
                        available_width * 0.55
                    };
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(page_list_width, panel_height),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                    let grid_columns = (((crate::modes::grid::scrollable_grid_width(ui)
                        + grid_spacing)
                        / (card_size.x + grid_spacing))
                        .floor() as usize)
                        .max(1);
                    let grid_item_count = visible_pages.len();
                    let page_rows = grid_item_count.div_ceil(grid_columns);
                    let shortcuts_blocked = self.state.exit_confirmation
                        || self.state.delete_confirmation.is_some()
                        || self.state.conversion_confirmation
                        || self.state.url_dialog.is_some()
                        || self.state.manifest_text_editor_open;
                    let (scroll_to_position, keyboard_action) = handle_page_grid_input(
                        ui.ctx(),
                        manifest,
                        &visible_pages,
                        &mut self.state.selected_page,
                        grid_columns,
                        reading_right_to_left,
                        shortcuts_blocked,
                    );
                    if let Some(action) = keyboard_action {
                        requested_page_action = Some(action);
                    }
                    let scroll_area = egui::ScrollArea::vertical()
                        .id_salt("comic_editor_page_grid_scroll")
                        .max_height(panel_height)
                        .auto_shrink([false, false]);
                    let scroll_area = if let Some(position) = scroll_to_position {
                        let row_height = card_size.y + ui.spacing().item_spacing.y;
                        let offset = (position / grid_columns) as f32 * row_height
                            - (panel_height - row_height) * 0.5;
                        scroll_area.vertical_scroll_offset(offset.max(0.0))
                    } else {
                        scroll_area
                    };
                    scroll_area.show_rows(ui, card_size.y, page_rows, |ui, rows| {
                            for row in rows {
                                let row_start = row * grid_columns;
                                let row_end = ((row + 1) * grid_columns).min(grid_item_count);
                                let positions: Vec<usize> = if reading_right_to_left {
                                    (row_start..row_end).rev().collect()
                                } else {
                                    (row_start..row_end).collect()
                                };
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = grid_spacing;
                                    crate::modes::grid::add_row_alignment_space(
                                        ui, grid_columns, row_end - row_start,
                                        card_size.x, grid_spacing, reading_right_to_left,
                                    );
                                    for position in positions {
                                            let card_rect = ui.allocate_space(card_size).1;
                                            let index = visible_pages[position];
                                            let page = &manifest.pages[index];
                                            let filename = page.filename.clone();
                                            let selected = self.state.selected_page.as_deref()
                                                == Some(filename.as_str());
                                            let stitch_number = if custom_stitching_enabled {
                                                if custom_spreads.has_pair_start(index) {
                                                    Some(1)
                                                } else if index > 0
                                                    && custom_spreads.has_pair_start(index - 1)
                                                {
                                                    Some(2)
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            let card_fill = if selected {
                                                ui.visuals().selection.bg_fill
                                            } else {
                                                ui.visuals().widgets.noninteractive.bg_fill
                                            };
                                            let card_stroke = if selected {
                                                egui::Stroke::new(
                                                    3.0_f32,
                                                    crate::config::selection_highlight_color(ui.ctx()),
                                                )
                                            } else {
                                                ui.visuals().widgets.noninteractive.bg_stroke
                                            };
                                            ui.painter().rect_filled(card_rect, 4.0, card_fill);
                                            ui.painter().rect_stroke(
                                                card_rect,
                                                4.0,
                                                card_stroke,
                                                egui::StrokeKind::Inside,
                                            );
                                            let mut card_ui = ui.new_child(
                                                egui::UiBuilder::new()
                                                    .max_rect(card_rect.shrink(8.0))
                                                    .layout(egui::Layout::top_down(
                                                        egui::Align::Center,
                                                    )),
                                            );
                                            card_ui.vertical_centered(|ui| {
                                                        let preview_rect = draw_page_preview(
                                                ui,
                                                &mut self.state.preview_textures,
                                                &self.state.previews,
                                                &self.state.loading_previews,
                                                self.state.preview_semaphore.clone(),
                                                self.preview_path.clone(),
                                                &filename,
                                                ui.ctx().clone(),
                                                &mut visible_previews,
                                                        );
                                                        if let Some(number) = stitch_number {
                                                let center = preview_rect.left_top()
                                                    + egui::vec2(11.0, 11.0);
                                                ui.painter().circle_filled(
                                                    center,
                                                    9.0,
                                                    egui::Color32::RED,
                                                );
                                                ui.painter().text(
                                                    center,
                                                    egui::Align2::CENTER_CENTER,
                                                    number.to_string(),
                                                    egui::FontId::proportional(11.0),
                                                    egui::Color32::WHITE,
                                                );
                                                        }
                                                        ui.label(format!("Page {:03}", index + 1));
                                                        ui.add(
                                                egui::Label::new(&filename)
                                                    .truncate()
                                                    .wrap_mode(egui::TextWrapMode::Truncate),
                                                        );
                                                        if !page.title.is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&page.title)
                                                            .small()
                                                            .weak(),
                                                    )
                                                    .truncate(),
                                                );
                                                        }
                                            });
                                            let card_response =
                                                page_card_response(ui, card_rect, &filename);
                                            card_response.context_menu(|ui| {
                                                requested_page_action = draw_page_edit_actions(
                                                    ui,
                                                    manifest,
                                                    index,
                                                    false,
                                                )
                                                .map(|action| (index, action));
                                            });
                                            let clicked =
                                                page_card_clicked(ui, card_rect, &card_response);
                                            if clicked {
                                                self.state.selected_page = Some(filename.clone());
                                                ui.memory_mut(|memory| {
                                                    memory.surrender_focus(card_response.id);
                                                });
                                                ui.painter().rect_stroke(
                                                    card_rect,
                                                    4.0,
                                                    egui::Stroke::new(
                                                        3.0_f32,
                                                        crate::config::selection_highlight_color(ui.ctx()),
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                            } else if !selected && card_response.hovered() {
                                                ui.painter().rect_stroke(
                                                    card_rect,
                                                    4.0,
                                                    ui.visuals().widgets.hovered.bg_stroke,
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            card_response.dnd_set_drag_payload(index);
                                            if let Some(page_move) = page_card_drop(
                                                ui, &card_response, index, reading_right_to_left,
                                            ) {
                                                drop_move = Some(page_move);
                                            }
                                    }
                                });
                            }
                        });
                    self.state
                        .preview_textures
                        .retain(|filename, _| visible_previews.contains(filename));
                    });
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), panel_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("comic_editor_selected_page_details")
                        .max_height(panel_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                    if let Some(selected_filename) = self.state.selected_page.as_deref()
                        && let Some(page_index) = manifest
                            .pages
                            .iter()
                            .position(|page| page.filename == selected_filename)
                    {
                        let page_number = page_index + 1;
                        let stitched_with_previous = page_index > 0
                            && manifest.has_stitch_start(page_index - 1);
                        let stitched_with_next = manifest.has_stitch_start(page_index);
                        let has_next_page = page_index + 1 < manifest.pages.len();
                        let can_stitch_next = stitched_with_next
                            || (has_next_page
                                && !stitched_with_previous
                                && !manifest.has_stitch_start(page_index + 1));
                        ui.separator();
                        ui.heading(format!(
                            "Page {page_number} · {}",
                            manifest.pages[page_index].filename
                        ));
                        if let Some(action) =
                            draw_page_edit_actions(ui, manifest, page_index, true)
                        {
                            requested_page_action = Some((page_index, action));
                        }
                        if !stitched_with_next && !can_stitch_next {
                            ui.small(if !has_next_page {
                                "There is no following page to stitch."
                            } else if stitched_with_previous {
                                "This page is already stitched to the previous page."
                            } else {
                                "The next page is already paired with another page."
                            });
                        }
                        let filename = &manifest.pages[page_index].filename;
                        if !crate::prelude::is_remote_source(filename) {
                            if self.state.rename_source.as_deref() != Some(filename) {
                                self.state.rename_source = Some(filename.clone());
                                self.state.rename_input = std::path::Path::new(filename)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or(filename)
                                    .to_owned();
                                self.state.rename_error = None;
                            }
                            ui.horizontal(|ui| {
                                ui.label("Filename");
                                ui.text_edit_singleline(&mut self.state.rename_input);
                                if ui.button("Rename").clicked() {
                                    rename_page = Some((filename.clone(), self.state.rename_input.clone()));
                                }
                            });
                            if let Some(error) = &self.state.rename_error {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                        }
                        let page = &mut manifest.pages[page_index];
                        if crate::prelude::is_remote_source(&page.filename) {
                            let source = page.filename.clone();
                            if checkbox_field(
                                ui,
                                "Store local copy",
                                &mut page.store_locally,
                                true,
                            ) {
                                store_locally_changes.push((source.clone(), page.store_locally));
                                changed = true;
                            }
                            if page.store_locally && ui.button("Refresh local copy").clicked() {
                                refresh_local_copy = Some(source);
                            }
                        }
                        changed |= edit_text(ui, "Page title", &mut page.title);
                        ui.label("Notes");
                        changed |= ui
                            .add(
                                egui::TextEdit::multiline(&mut page.note)
                                    .desired_rows(4)
                                    .hint_text("Notes, caption, or description for this page"),
                            )
                            .changed();
                        changed |= edit_string_list(ui, "Page tags", &mut page.tags);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label("Select a page to edit its metadata and stitching.");
                        });
                    }
                    });
                    });
                    });
                    if let Some((page_index, action)) = requested_page_action {
                        match action {
                            PageEditAction::Inspect => {
                                inspect_page =
                                    manifest.pages.get(page_index).map(|page| page.filename.clone());
                            }
                            PageEditAction::MoveUp if page_index > 0 => {
                                drop_move = Some((page_index, page_index - 1));
                            }
                            PageEditAction::MoveDown
                                if page_index + 1 < manifest.pages.len() =>
                            {
                                drop_move = Some((page_index, page_index + 1));
                            }
                            PageEditAction::ToggleStitch => {
                                let stitched_with_next = manifest.has_stitch_start(page_index);
                                match manifest.set_stitch(page_index, !stitched_with_next) {
                                    Ok(()) => {
                                        changed = true;
                                        if !stitched_with_next {
                                            let mut reading =
                                                manifest.reading.unwrap_or(self.default_reading);
                                            enable_custom_spread_mode(&mut reading);
                                            manifest.reading = Some(reading);
                                        }
                                    }
                                    Err(error) => page_action_error = Some(error.to_string()),
                                }
                            }
                            PageEditAction::Delete => {
                                request_page_deletion =
                                    manifest.pages.get(page_index).map(|page| page.filename.clone());
                            }
                            PageEditAction::MoveUp | PageEditAction::MoveDown => {}
                        }
                    }
                    if let Some((from, to)) = drop_move
                        && from < manifest.pages.len()
                        && to < manifest.pages.len()
                    {
                        changed |= manifest.move_page(from, to);
                    }
                    } else {
                        ui.small("Pages are shown read-only in RAR and 7z archives.");
                        for (index, page) in manifest.pages.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("{:03}", index + 1));
                                ui.label(&page.filename);
                                if !page.title.is_empty() {
                                    ui.weak(&page.title);
                                }
                            });
                        }
                    }
                });

                if supports_advanced_editor
                    && let Some(action) = add_page_action
                {
                    if let Some(url_action) = action.url_action() {
                        self.state.url_dialog = Some(url_action);
                        self.state.url_input.clear();
                        self.state.url_error = None;
                    } else {
                        request_local_page_picker = true;
                    }
                }
                if let Some(error) = page_action_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }

                self.state.dirty |= changed;
            });

        let overlay_anchor = ui.max_rect();
        if self.state.exit_confirmation {
            let mut save_and_exit = false;
            let mut discard_and_exit = false;
            let mut keep_editing = false;
            centered_overlay(
                ui.ctx(),
                overlay_anchor,
                "manifest-unsaved-exit-overlay",
                egui::vec2(460.0, 190.0),
                |ui| {
                    ui.heading("Unsaved changes");
                    ui.label("Save or discard your edits before leaving the editor.");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Keep editing").clicked() {
                            keep_editing = true;
                        }
                        if ui
                            .add_enabled(self.state.dirty, egui::Button::new("Discard and exit"))
                            .clicked()
                        {
                            discard_and_exit = true;
                        }
                        if ui
                            .add_enabled(self.state.dirty, egui::Button::new("Save and exit"))
                            .clicked()
                        {
                            save_and_exit = true;
                        }
                    });
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        keep_editing = true;
                    }
                },
            );
            if save_and_exit {
                saved = true;
                exit_after_save = true;
                self.state.exit_confirmation = false;
            } else if discard_and_exit {
                discard = true;
                self.state.exit_confirmation = false;
            } else if keep_editing {
                self.state.exit_confirmation = false;
            }
        }
        if let Some(source) = request_page_deletion {
            self.state.delete_confirmation = Some(source);
        }
        if let Some(source) = self.state.delete_confirmation.clone() {
            let mut confirm = false;
            let mut cancel = false;
            centered_overlay(
                ui.ctx(),
                overlay_anchor,
                "manifest-page-delete-overlay",
                egui::vec2(460.0, 190.0),
                |ui| {
                    ui.heading("Delete page?");
                    ui.label(format!("Remove {source} from this comic?"));
                    ui.label(
                        "Saving removes the page and its stored image/cache assets. Discarding changes keeps them.",
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(
                                egui::RichText::new("Delete Page")
                                    .color(ui.visuals().error_fg_color),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                },
            );
            if !confirm && !cancel && delete_confirmation_was_open {
                confirm = confirmation_enter_pressed(ui.ctx());
            }
            if confirm {
                if let Some(index) = manifest
                    .pages
                    .iter()
                    .position(|page| page.filename == source)
                {
                    let is_remote = crate::prelude::is_remote_source(&source);
                    if manifest.remove_page(index) {
                        self.state.pending_deleted_pages.push(source.clone());
                        if is_remote {
                            self.state
                                .pending_removed_assets
                                .push(crate::prelude::remote_page_snapshot_path(&source));
                            self.state
                                .pending_removed_assets
                                .push(crate::prelude::remote_page_thumbnail_path(&source));
                        } else {
                            self.state.pending_removed_assets.push(source.clone());
                        }
                        self.state.selected_page = manifest
                            .pages
                            .get(index.saturating_sub(1))
                            .map(|page| page.filename.clone());
                        self.state.preview_textures.remove(&source);
                        self.state
                            .previews
                            .lock()
                                .map_err(|_| {
                                    AppError::PoisonedResource("page preview cache".to_string())
                                })?
                            .pop(&source);
                        self.state.dirty = true;
                    }
                }
                self.state.delete_confirmation = None;
            } else if cancel {
                self.state.delete_confirmation = None;
            }
        }
        if self.state.manifest_text_editor_open {
            let mut apply = false;
            let mut cancel = false;
            let mut open = self.state.manifest_text_editor_open;
            egui::Window::new("Edit manifest TOML")
                .id(egui::Id::unique("manifest-text-editor-window-v2"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size(egui::vec2(820.0, 520.0))
                .min_width(460.0)
                .min_height(340.0)
                .max_height(680.0)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        "Apply validates and updates the draft. Use Save Changes to write it to the comic.",
                    );
                    let editor_height = (ui.available_height() - 44.0).max(240.0);
                    let response = egui::ScrollArea::vertical()
                        .id_salt("manifest-text-editor-scroll")
                        .auto_shrink([false, true])
                        .max_height(editor_height.min(400.0))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.state.manifest_text)
                                    .font(egui::TextStyle::Monospace)
                                    .code_editor()
                                    .desired_rows(24)
                                    .desired_width(ui.available_width()),
                            )
                        })
                        .inner;
                    if response.changed() {
                        self.state.manifest_text_error = None;
                    }
                    if let Some(error) = &self.state.manifest_text_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Apply to Draft").clicked() {
                            apply = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                });
            if cancel {
                open = false;
                self.state.manifest_text_error = None;
            } else if apply {
                match toml::from_str::<Manifest>(&self.state.manifest_text) {
                    Ok(mut edited_manifest) => {
                        let mut edited_filenames = self.archive.backend.list_images();
                        for page in &edited_manifest.pages {
                            if crate::prelude::is_remote_source(&page.filename)
                                && !edited_filenames.contains(&page.filename)
                            {
                                edited_filenames.push(page.filename.clone());
                            }
                        }
                        edited_manifest.synchronize_pages(&edited_filenames);
                        for page in &edited_manifest.pages {
                            let was_stored = manifest
                                .pages
                                .iter()
                                .find(|current| current.filename == page.filename)
                                .is_some_and(|current| current.store_locally);
                            if was_stored != page.store_locally
                                && crate::prelude::is_remote_source(&page.filename)
                            {
                                store_locally_changes
                                    .push((page.filename.clone(), page.store_locally));
                            }
                        }
                        *manifest = edited_manifest;
                        if self.state.selected_page.as_ref().is_some_and(|selected| {
                            !manifest.pages.iter().any(|page| &page.filename == selected)
                        }) {
                            self.state.selected_page = None;
                        }
                        self.state.dirty = true;
                        open = false;
                        self.state.manifest_text_error = None;
                    }
                    Err(error) => {
                        self.state.manifest_text_error = Some(error.to_string());
                    }
                }
            }
            self.state.manifest_text_editor_open = open;
        }
        if let Some(action) = self.state.url_dialog {
            let mut submit = false;
            let mut cancel = false;
            let title = match action {
                PageUrlAction::DownloadIntoComic => "Download image into comic",
                PageUrlAction::KeepRemote => "Add web page",
            };
            centered_overlay(
                ui.ctx(),
                overlay_anchor,
                "manifest-page-url-overlay",
                egui::vec2(420.0, 184.0),
                |ui| {
                    ui.heading(title);
                    ui.label("Paste a direct HTTP(S) image URL.");
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.state.url_input)
                            .desired_width(ui.available_width())
                            .hint_text("https://example.com/page.jpg"),
                    );
                    if input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if let Some(error) = &self.state.url_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Go").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                },
            );
            if submit {
                let source = self.state.url_input.trim().to_owned();
                if crate::prelude::is_remote_source(&source) {
                    url_submission = Some((action, source));
                    self.state.url_error = None;
                } else {
                    self.state.url_error =
                        Some("Enter a valid HTTP or HTTPS image URL.".to_owned());
                }
            }
            if cancel {
                self.state.url_dialog = None;
                self.state.url_error = None;
            }
        }

        if self.state.conversion_confirmation {
            let mut convert = false;
            let mut cancel = false;
            centered_overlay(
                ui.ctx(),
                overlay_anchor,
                "manifest-conversion-overlay",
                egui::vec2(440.0, 190.0),
                |ui| {
                    ui.heading("Convert to CBZ?");
                    ui.label(
                        "A CBZ copy will be created beside this archive. Recent and bookmarked paths will be updated.",
                    );
                    if self.auto_delete_source_after_conversion {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "The original archive will be deleted after conversion succeeds.",
                        );
                    } else {
                        ui.label("The original archive will be kept.");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Convert").clicked() {
                            convert = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                },
            );
            if !convert && !cancel && conversion_confirmation_was_open {
                convert = confirmation_enter_pressed(ui.ctx());
            }
            if convert {
                self.state.conversion_confirmation = false;
                conversion_requested = true;
            } else if cancel {
                self.state.conversion_confirmation = false;
            }
        }

        if let Some((source, name)) = rename_page {
            match stage_page_rename(
                self.archive,
                manifest,
                &source,
                &name,
                &mut self.state.staged_assets,
                &mut self.state.pending_deleted_pages,
                &mut self.state.pending_removed_assets,
            )
            .await
            {
                Ok(target) => {
                    self.state.selected_page = Some(target);
                    self.state.rename_source = None;
                    self.state.rename_error = None;
                    self.state.dirty = true;
                    self.state.preview_textures.remove(&source);
                    self.state
                        .previews
                        .lock()
                        .map_err(|_| {
                            AppError::PoisonedResource("page preview cache".to_string())
                        })?
                        .pop(&source);
                    ui.ctx().request_repaint();
                }
                Err(error) => self.state.rename_error = Some(error.to_string()),
            }
        }

        if discard {
            for asset in self.state.staged_assets.clone() {
                self.archive.remove_archive_asset(&asset).await?;
            }
            self.state.discard();
            return Ok(ManifestEditorAction::Exit);
        }

        if let Some(name) = rename_comic
            && !self.state.dirty
        {
            return Ok(ManifestEditorAction::Rename(name));
        }

        if !saved
            && !conversion_requested
            && !request_local_page_picker
            && url_submission.is_none()
            && store_locally_changes.is_empty()
            && refresh_local_copy.is_none()
            && self.state.dropped_files.is_empty()
        {
            if let Some(source) = inspect_page {
                let (first, second) = inspection_sources(manifest, &source);
                return Ok(ManifestEditorAction::Inspect(first, second));
            }
            return Ok(if exit {
                ManifestEditorAction::Exit
            } else {
                ManifestEditorAction::Continue
            });
        }

        let mut new_snapshots = Vec::new();
        for (source, store_locally) in &store_locally_changes {
            if *store_locally {
                let path = crate::prelude::remote_page_snapshot_path(source);
                if self.archive.read_archive_asset_sync(&path)?.is_none() {
                    new_snapshots.push(path);
                }
            }
        }
        let new_refreshed_snapshot = if let Some(source) = &refresh_local_copy {
            let path = crate::prelude::remote_page_snapshot_path(source);
            self.archive
                .read_archive_asset_sync(&path)?
                .is_none()
                .then_some(path)
        } else {
            None
        };

        let mut editor = ComicEditor::new(self.archive, manifest);
        for source in &self.state.pending_deleted_pages {
            if let Some(index) = editor
                .manifest_mut()
                .pages
                .iter()
                .position(|page| page.filename == *source)
            {
                editor.manifest_mut().remove_page(index);
            }
        }
        let dropped_files = std::mem::take(&mut self.state.dropped_files);
        if !dropped_files.is_empty() {
            if supports_advanced_editor {
                self.state.drop_errors = import_dropped_pages(
                    &mut editor,
                    dropped_files,
                    &mut self.state.staged_assets,
                    &mut self.state.selected_page,
                    &mut self.state.dirty,
                )
                .await;
            } else {
                self.state.drop_errors = vec![
                    "Adding pages is unavailable for this archive. Convert it to CBZ first."
                        .to_owned(),
                ];
            }
            ui.ctx().request_repaint();
        }
        if request_local_page_picker
            && let Some(paths) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
                .pick_files()
        {
            for path in paths {
                let bytes = tokio::fs::read(&path).await?;
                let source = editor.add_local_page(&bytes).await?;
                if !self.state.staged_assets.contains(&source) {
                    self.state.staged_assets.push(source.clone());
                }
                self.state.selected_page = Some(source);
                actions_changed = true;
            }
        }

        if let Some((action, url)) = url_submission {
            let result = match action {
                PageUrlAction::KeepRemote => editor.add_remote_page(&url).map(|()| url.clone()),
                PageUrlAction::DownloadIntoComic => editor.download_remote_page(&url).await,
            };
            match result {
                Ok(source) => {
                    if matches!(action, PageUrlAction::DownloadIntoComic) {
                        if !self.state.staged_assets.contains(&source) {
                            self.state.staged_assets.push(source.clone());
                        }
                    } else {
                        self.state
                            .pending_deleted_pages
                            .retain(|deleted| deleted != &source);
                        let thumbnail = crate::prelude::remote_page_thumbnail_path(&source);
                        if !self.state.staged_assets.contains(&thumbnail) {
                            self.state.staged_assets.push(thumbnail);
                        }
                    }
                    self.state.selected_page = Some(source);
                    self.state.url_dialog = None;
                    self.state.url_error = None;
                    actions_changed = true;
                }
                Err(error) => {
                    self.state.url_dialog = Some(action);
                    self.state.url_error = Some(error.to_string());
                }
            }
        }

        for (source, store_locally) in store_locally_changes {
            let new_snapshot = store_locally
                .then(|| crate::prelude::remote_page_snapshot_path(&source))
                .filter(|path| new_snapshots.contains(path));
            editor.set_store_locally(&source, store_locally).await?;
            if let Some(asset) = new_snapshot {
                if !self.state.staged_assets.contains(&asset) {
                    self.state.staged_assets.push(asset);
                }
            }
            actions_changed = true;
        }

        if let Some(source) = refresh_local_copy {
            editor.refresh_local_copy(&source).await?;
            if let Some(asset) = new_refreshed_snapshot {
                if !self.state.staged_assets.contains(&asset) {
                    self.state.staged_assets.push(asset);
                }
            }
            self.state.preview_textures.remove(&source);
            self.state
                .previews
                .lock()
                .map_err(|_| AppError::PoisonedResource("page preview cache".to_string()))?
                .pop(&source);
        }

        self.state.dirty |= actions_changed;
        if saved {
            editor.save().await?;
            drop(editor);
            cleanup_staged_assets(
                self.archive,
                manifest,
                &self.state.staged_assets,
                &self.state.pending_removed_assets,
            )
            .await?;
            self.state.staged_assets.clear();
            self.state.pending_deleted_pages.clear();
            self.state.pending_removed_assets.clear();
            self.state.dirty = false;
            self.state.exit_confirmation = false;
            return Ok(if exit_after_save {
                ManifestEditorAction::SavedAndExit
            } else {
                ManifestEditorAction::Saved
            });
        }
        if conversion_requested {
            if self.state.dirty {
                editor.save().await?;
                drop(editor);
                cleanup_staged_assets(
                    self.archive,
                    manifest,
                    &self.state.staged_assets,
                    &self.state.pending_removed_assets,
                )
                .await?;
                self.state.staged_assets.clear();
                self.state.pending_deleted_pages.clear();
                self.state.pending_removed_assets.clear();
                self.state.dirty = false;
            }
            return Ok(ManifestEditorAction::Convert);
        }

        if let Some(source) = inspect_page {
            let (first, second) = inspection_sources(manifest, &source);
            return Ok(ManifestEditorAction::Inspect(first, second));
        }

        if exit {
            Ok(ManifestEditorAction::Exit)
        } else {
            Ok(ManifestEditorAction::Continue)
        }
    }
}

async fn cleanup_staged_assets(
    archive: &mut ImageArchive,
    manifest: &Manifest,
    staged_assets: &[String],
    pending_removed_assets: &[String],
) -> Result<(), AppError> {
    for asset in staged_assets.iter().chain(pending_removed_assets) {
        let retained = manifest.pages.iter().any(|page| page.filename == *asset)
            || manifest.pages.iter().any(|page| {
                crate::prelude::is_remote_source(&page.filename)
                    && ((page.store_locally
                        && crate::prelude::remote_page_snapshot_path(&page.filename) == *asset)
                        || crate::prelude::remote_page_thumbnail_path(&page.filename) == *asset)
            });
        if !retained {
            archive.remove_archive_asset(asset).await?;
        }
    }
    Ok(())
}

async fn stage_page_rename(
    archive: &mut ImageArchive,
    manifest: &mut Manifest,
    source: &str,
    name: &str,
    staged_assets: &mut Vec<String>,
    pending_deleted_pages: &mut Vec<String>,
    pending_removed_assets: &mut Vec<String>,
) -> Result<String, AppError> {
    if crate::prelude::is_remote_source(source) {
        return Err(AppError::InvalidInput(
            "URL-backed pages cannot be renamed as files.".into(),
        ));
    }
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\'])
        || name.trim() != name
    {
        return Err(AppError::InvalidInput(
            "Enter a valid filename without a directory path.".into(),
        ));
    }
    let old_name = source.rsplit('/').next().unwrap_or(source);
    let old_extension = std::path::Path::new(old_name)
        .extension()
        .and_then(|ext| ext.to_str());
    let new_extension = std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str());
    if !matches!((old_extension, new_extension), (Some(old), Some(new)) if old.eq_ignore_ascii_case(new))
    {
        return Err(AppError::InvalidInput(
            "Keep the original image file extension.".into(),
        ));
    }
    let target = source
        .rsplit_once('/')
        .map_or_else(|| name.to_owned(), |(parent, _)| format!("{parent}/{name}"));
    if target.eq_ignore_ascii_case(source) {
        return Err(AppError::InvalidInput("Choose a different filename.".into()));
    }
    let index = manifest
        .pages
        .iter()
        .position(|page| page.filename == source)
        .ok_or_else(|| AppError::InvalidState("The page is no longer in the comic.".into()))?;
    if manifest
        .pages
        .iter()
        .any(|page| page.filename.eq_ignore_ascii_case(&target))
        || archive
            .backend
            .list_images()
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&target))
        || archive.read_archive_asset_sync(&target)?.is_some()
    {
        return Err(AppError::InvalidInput(
            "A file with that name already exists.".into(),
        ));
    }
    let bytes = archive
        .read_archive_asset_sync(source)?
        .ok_or_else(|| AppError::InvalidState(format!("Could not find page file {source}.")))?;
    archive.write_archive_asset(&target, &bytes).await?;
    manifest.pages[index].filename = target.clone();
    staged_assets.push(target.clone());
    if !pending_deleted_pages.iter().any(|item| item == source) {
        pending_deleted_pages.push(source.to_owned());
    }
    if !pending_removed_assets.iter().any(|item| item == source) {
        pending_removed_assets.push(source.to_owned());
    }
    Ok(target)
}

async fn import_dropped_pages(
    editor: &mut ComicEditor<'_>,
    files: Vec<egui::DroppedFileHandle>,
    staged_assets: &mut Vec<String>,
    selected_page: &mut Option<String>,
    dirty: &mut bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    for file in files {
        let label = file.path().display().to_string();
        let bytes = tokio::task::spawn_blocking(move || file.bytes())
            .await
            .map_err(|error| format!("Could not read dropped file: {error}"))
            .and_then(|result| result);
        let result = match bytes {
            Ok(bytes) => editor
                .add_local_page(&bytes)
                .await
                .map_err(|error| error.to_string()),
            Err(error) => Err(error),
        };
        match result {
            Ok(source) => {
                if !staged_assets.contains(&source) {
                    staged_assets.push(source.clone());
                }
                *selected_page = Some(source);
                *dirty = true;
            }
            Err(error) => errors.push(format!("Could not add {label}: {error}")),
        }
    }
    errors
}

fn centered_overlay(
    ctx: &Context,
    anchor: egui::Rect,
    id: &str,
    size: egui::Vec2,
    contents: impl FnOnce(&mut Ui),
) {
    let id = egui::Id::unique(id);
    let layer = egui::LayerId::new(egui::Order::Foreground, id);
    ctx.layer_painter(layer)
        .rect_filled(anchor, 6.0, egui::Color32::from_black_alpha(96));
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(anchor.center() - size * 0.5)
        .show(ctx, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(size.x - 24.0);
                contents(ui);
            });
        });
}

fn confirmation_enter_pressed(ctx: &Context) -> bool {
    if ctx.text_edit_focused() || ctx.any_popup_open() {
        return false;
    }
    let pressed = ctx.input(|input| {
        input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::Enter,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::NONE)
            )
        })
    });
    pressed && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}

fn checkbox_field(ui: &mut Ui, label: &str, value: &mut bool, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            let label_response = ui.add_sized(
                egui::vec2(128.0, ui.spacing().interact_size.y),
                egui::Label::new(label).sense(egui::Sense::click()),
            );
            let mut changed = label_response.clicked();
            if changed {
                *value = !*value;
            }
            changed |= ui.checkbox(value, "").changed();
            changed
        })
        .inner
    })
    .inner
}

fn enable_custom_spread_mode(reading: &mut ReadingSettings) {
    reading.dual_page_mode = true;
    reading.spread_mode = SpreadMode::Custom;
}

fn inspection_sources(manifest: &Manifest, source: &str) -> (String, Option<String>) {
    let filenames: Vec<_> = manifest
        .pages
        .iter()
        .map(|page| page.filename.clone())
        .collect();
    let Some(page) = filenames.iter().position(|filename| filename == source) else {
        return (source.to_owned(), None);
    };
    let layout = crate::modes::CustomSpreadLayout::from_manifest(&filenames, &manifest.stitches);
    let first = layout.spread_start(page);
    (
        filenames[first].clone(),
        layout
            .second_page(first)
            .map(|second| filenames[second].clone()),
    )
}

fn handle_page_grid_input(
    ctx: &Context,
    manifest: &Manifest,
    visible_pages: &[usize],
    selected_page: &mut Option<String>,
    columns: usize,
    right_to_left: bool,
    shortcuts_blocked: bool,
) -> (Option<usize>, Option<(usize, PageEditAction)>) {
    if shortcuts_blocked
        || ctx.egui_wants_keyboard_input()
        || ctx.any_popup_open()
        || visible_pages.is_empty()
    {
        return (None, None);
    }

    use crate::controls::{ControlAction, pressed};
    let (left, right, up, down, delete, select) = (
        pressed(ctx, ControlAction::Left),
        pressed(ctx, ControlAction::Right),
        pressed(ctx, ControlAction::Up),
        pressed(ctx, ControlAction::Down),
        pressed(ctx, ControlAction::DeletePage),
        pressed(ctx, ControlAction::Select),
    );
    let current = selected_page.as_deref().and_then(|selected| {
        visible_pages
            .iter()
            .position(|&index| manifest.pages[index].filename == selected)
    });
    if left || right || up || down {
        let next = current.map_or(0, |position| {
            crate::modes::grid::move_grid_selection(
                position,
                visible_pages.len(),
                columns,
                left,
                right,
                up,
                down,
                right_to_left,
            )
        });
        if current != Some(next) {
            *selected_page = Some(manifest.pages[visible_pages[next]].filename.clone());
            return (Some(next), None);
        }
    } else if delete {
        return (
            None,
            current.map(|position| (visible_pages[position], PageEditAction::Delete)),
        );
    } else if select {
        return (
            None,
            current.map(|position| (visible_pages[position], PageEditAction::Inspect)),
        );
    }
    (None, None)
}

fn page_card_drop(
    ui: &Ui,
    response: &egui::Response,
    target: usize,
    right_to_left: bool,
) -> Option<(usize, usize)> {
    let pointer_x = ui.input(|input| input.pointer.interact_pos().map(|pos| pos.x))?;
    if let Some(from) = response.dnd_hover_payload::<usize>() {
        let (_, marker_x) =
            page_drop_target(*from, target, response.rect, pointer_x, right_to_left);
        ui.painter().line_segment(
            [
                egui::pos2(marker_x, response.rect.top()),
                egui::pos2(marker_x, response.rect.bottom()),
            ],
            egui::Stroke::new(3.0, crate::config::selection_highlight_color(ui.ctx())),
        );
    }
    let from = response.dnd_release_payload::<usize>()?;
    let (to, _) = page_drop_target(*from, target, response.rect, pointer_x, right_to_left);
    (*from != to).then_some((*from, to))
}

fn page_drop_target(
    from: usize,
    target: usize,
    rect: egui::Rect,
    pointer_x: f32,
    right_to_left: bool,
) -> (usize, f32) {
    let left = pointer_x < rect.center().x;
    let before = left != right_to_left;
    let insertion = target + usize::from(!before);
    let destination = insertion - usize::from(from < insertion);
    (destination, if left { rect.left() } else { rect.right() })
}

fn page_card_response(ui: &mut Ui, rect: egui::Rect, filename: &str) -> egui::Response {
    ui.interact(
        rect,
        ui.make_persistent_id(("comic_page_action", filename)),
        egui::Sense::click_and_drag(),
    )
}

fn page_card_clicked(ui: &Ui, rect: egui::Rect, response: &egui::Response) -> bool {
    response.clicked()
        || ui.input(|input| {
            input.pointer.button_clicked(egui::PointerButton::Primary)
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| rect.contains(position))
        })
}

fn response_clicked_or_pointer_clicked(ui: &Ui, response: &egui::Response) -> bool {
    response.clicked()
        || ui.input(|input| {
            input.pointer.button_clicked(egui::PointerButton::Primary)
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| response.rect.contains(position))
        })
}

fn draw_add_page_buttons(ui: &mut Ui) -> Option<AddPageAction> {
    let mut selected = None;
    ui.horizontal(|ui| {
        for action in [
            AddPageAction::LocalImages,
            AddPageAction::DownloadImage,
            AddPageAction::RemotePage,
        ] {
            let response = ui.button(action.label());
            if response_clicked_or_pointer_clicked(ui, &response) {
                selected = Some(action);
            }
        }
    });
    selected
}

fn draw_page_edit_actions(
    ui: &mut Ui,
    manifest: &Manifest,
    page_index: usize,
    horizontal: bool,
) -> Option<PageEditAction> {
    let stitched_with_previous =
        page_index > 0 && manifest.has_stitch_start(page_index.saturating_sub(1));
    let stitched_with_next = manifest.has_stitch_start(page_index);
    let has_next_page = page_index + 1 < manifest.pages.len();
    let can_stitch_next = stitched_with_next
        || (has_next_page && !stitched_with_previous && !manifest.has_stitch_start(page_index + 1));
    let mut selected = None;
    let mut draw_actions = |ui: &mut Ui| {
        let inspect = ui.button("Inspect");
        if response_clicked_or_pointer_clicked(ui, &inspect) {
            selected = Some(PageEditAction::Inspect);
        }
        let move_up = ui.add_enabled(page_index > 0, egui::Button::new("Move up"));
        if response_clicked_or_pointer_clicked(ui, &move_up) {
            selected = Some(PageEditAction::MoveUp);
        }
        let move_down = ui.add_enabled(has_next_page, egui::Button::new("Move down"));
        if response_clicked_or_pointer_clicked(ui, &move_down) {
            selected = Some(PageEditAction::MoveDown);
        }
        let stitch_label = if stitched_with_next {
            "Unstitch Next"
        } else {
            "Stitch Next"
        };
        let stitch = ui.add_enabled(can_stitch_next, egui::Button::new(stitch_label));
        if response_clicked_or_pointer_clicked(ui, &stitch) {
            selected = Some(PageEditAction::ToggleStitch);
        }
        let delete =
            ui.button(egui::RichText::new("Delete Page").color(ui.visuals().error_fg_color));
        if response_clicked_or_pointer_clicked(ui, &delete) {
            selected = Some(PageEditAction::Delete);
        }
    };
    if horizontal {
        ui.horizontal(|ui| draw_actions(ui));
    } else {
        ui.vertical(|ui| draw_actions(ui));
    }
    selected
}

fn edit_text(ui: &mut Ui, label: &str, value: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            egui::vec2(88.0, ui.spacing().interact_size.y),
            egui::Label::new(label),
        );
        changed = ui
            .add(egui::TextEdit::singleline(value).desired_width(ui.available_width()))
            .changed();
    });
    changed
}

fn draw_page_preview(
    ui: &mut Ui,
    textures: &mut HashMap<String, TextureHandle>,
    previews: &Arc<Mutex<LruCache<String, Result<Arc<DynamicImage>, String>>>>,
    loading: &Arc<Mutex<HashSet<String>>>,
    semaphore: Arc<tokio::sync::Semaphore>,
    archive_path: PathBuf,
    filename: &str,
    ctx: Context,
    visible_previews: &mut HashSet<String>,
) -> egui::Rect {
    let rect = ui.allocate_space(egui::vec2(116.0, 112.0)).1;
    if !ui.is_rect_visible(rect) {
        return rect;
    }

    visible_previews.insert(filename.to_owned());
    let preview = previews.lock().unwrap().get(filename).cloned();
    if preview.is_none() && loading.lock().unwrap().insert(filename.to_owned()) {
        let filename = filename.to_owned();
        let previews = previews.clone();
        let loading = loading.clone();
        tokio::spawn(async move {
            let image_filename = filename.clone();
            let result = match semaphore.acquire().await {
                Ok(_permit) => tokio::task::spawn_blocking(move || {
                    let bytes = read_preview_bytes(&archive_path, &image_filename)?;
                    image::load_from_memory(&bytes)
                        .map(|image| Arc::new(image.thumbnail(116, 76)))
                        .map_err(|error| format!("Could not decode page thumbnail: {error}"))
                })
                .await
                .map_err(|error| format!("Preview task failed: {error}"))
                .and_then(|result| result),
                Err(error) => Err(format!("Preview loading unavailable: {error}")),
            };
            previews.lock().unwrap().put(filename.clone(), result);
            loading.lock().unwrap().remove(&filename);
            ctx.request_repaint();
        });
    }

    match preview {
        Some(Ok(image)) => {
            let texture = textures.entry(filename.to_owned()).or_insert_with(|| {
                let rgba = image.to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                ui.ctx().load_texture(
                    format!("comic_editor_preview_{filename}"),
                    color,
                    egui::TextureOptions::default(),
                )
            });
            let image_rect = crate::modes::grid::fit_thumbnail_rect(
                rect,
                texture.resolution()[0] as f32,
                texture.resolution()[1] as f32,
                112.0,
            );
            ui.painter().image(
                texture.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            image_rect
        }
        Some(Err(error)) => {
            ui.painter()
                .rect_filled(rect, 3.0, ui.visuals().widgets.noninteractive.bg_fill);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Preview unavailable",
                egui::FontId::proportional(11.0),
                ui.visuals().weak_text_color(),
            );
            ui.painter().rect_stroke(
                rect,
                3.0,
                egui::Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
                egui::StrokeKind::Inside,
            );
            ui.interact(
                rect,
                ui.scope_id().with(("preview_error", filename)),
                egui::Sense::hover(),
            )
            .on_hover_text(error);
            rect
        }
        None => {
            ui.painter()
                .rect_filled(rect, 3.0, ui.visuals().widgets.noninteractive.bg_fill);
            let spinner = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
            ui.put(spinner, egui::Spinner::new().size(24.0));
            rect
        }
    }
}

fn read_preview_bytes(path: &std::path::Path, filename: &str) -> Result<Vec<u8>, String> {
    fn read_from<T: ImageArchiveTrait + Send + Sync>(
        backend: T,
        filename: &str,
    ) -> Result<Vec<u8>, String> {
        if is_remote_source(filename) {
            for asset in [
                remote_page_thumbnail_path(filename),
                remote_page_snapshot_path(filename),
            ] {
                if let Some(bytes) = backend
                    .read_archive_asset_sync(&asset)
                    .map_err(|error| format!("Could not read cached page preview: {error}"))?
                    && image::load_from_memory(&bytes).is_ok()
                {
                    return Ok(bytes);
                }
            }
            let mut web = WebImageArchive::new_with_temp_files(backend, Manifest::default(), false)
                .map_err(|error| format!("Could not initialize page preview: {error}"))?;
            web.read_image_by_name_sync(filename)
                .map_err(|error| format!("Could not load page preview: {error}"))
        } else {
            let mut backend = backend;
            backend
                .read_image_by_name_sync(filename)
                .map_err(|error| format!("Could not read page for preview: {error}"))
        }
    }

    if path.is_dir() {
        let backend = comic_archive::FolderImageArchive::new(path)
            .map_err(|error| format!("Could not open comic folder: {error}"))?;
        read_from(backend, filename)
    } else {
        let backend = ZipImageArchive::new(path)
            .map_err(|error| format!("Could not open comic archive: {error}"))?;
        read_from(backend, filename)
    }
}

fn edit_string_list(ui: &mut Ui, label: &str, values: &mut Vec<String>) -> bool {
    let mut text = values.join(", ");
    let changed = ui
        .horizontal(|ui| {
            ui.add_sized(
                egui::vec2(88.0, ui.spacing().interact_size.y),
                egui::Label::new(label),
            );
            ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(ui.available_width())
                    .hint_text("Separate items with commas"),
            )
            .changed()
        })
        .inner;
    if changed {
        *values = text
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use comic_archive::model::PageMetadata;
    use std::cell::Cell;

    #[tokio::test]
    async fn editor_partial_rtl_row_aligns_with_full_row() {
        use std::io::Write;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("comic.cbz");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for index in 0..7 {
            zip.start_file(
                format!("page-{index}.png"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(b"page data").unwrap();
        }
        zip.finish().unwrap();
        let mut archive = ImageArchive::process_with_web_cache(&path, false)
            .await
            .unwrap();
        let mut state = ManifestEditorState::default();
        let ctx = egui::Context::default();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1300.0, 1800.0),
                )),
                ..Default::default()
            },
            |ui| {
                let mut editor = ManifestEditor::new(
                    &mut archive,
                    ReadingSettings::default(),
                    true,
                    false,
                    &mut state,
                );
                futures::executor::block_on(editor.ui(ui)).unwrap();
            },
        );
        let cards: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.size() == egui::vec2(142.0, 190.0)
                        && rect.fill != egui::Color32::TRANSPARENT =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(cards.len(), 7);
        let full_row: Vec<_> = cards
            .iter()
            .filter(|rect| rect.top() == cards[0].top())
            .collect();
        let last_row: Vec<_> = cards
            .iter()
            .filter(|rect| rect.top() > cards[0].top())
            .collect();
        assert!(!last_row.is_empty());
        assert!(last_row.len() < full_row.len());
        assert_eq!(
            last_row.last().unwrap().right(),
            full_row.last().unwrap().right()
        );
        output.drop_without_applying_deltas();
    }

    #[test]
    fn page_drop_marker_matches_inserted_position_in_both_reading_directions() {
        let rect = egui::Rect::from_min_max(egui::pos2(10.0, 0.0), egui::pos2(110.0, 100.0));
        for (from, target, pointer_x, right_to_left, expected_index, expected_x) in [
            (0, 2, 20.0, false, 1, 10.0),
            (0, 2, 100.0, false, 2, 110.0),
            (3, 1, 20.0, false, 1, 10.0),
            (3, 1, 100.0, false, 2, 110.0),
            (0, 2, 20.0, true, 2, 10.0),
            (0, 2, 100.0, true, 1, 110.0),
            (3, 1, 20.0, true, 2, 10.0),
            (3, 1, 100.0, true, 1, 110.0),
            (1, 1, 20.0, false, 1, 10.0),
            (1, 1, 100.0, false, 1, 110.0),
        ] {
            let (destination, marker_x) =
                page_drop_target(from, target, rect, pointer_x, right_to_left);
            assert_eq!((destination, marker_x), (expected_index, expected_x));
            let mut manifest = Manifest {
                pages: (0..4)
                    .map(|index| PageMetadata {
                        filename: index.to_string(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            assert!(manifest.move_page(from, destination));
            assert_eq!(manifest.pages[destination].filename, from.to_string());
        }
    }

    #[test]
    fn dragging_page_shows_insertion_line_and_drops_on_that_side() {
        let ctx = egui::Context::default();
        let rects = Cell::new([egui::Rect::NOTHING; 3]);
        let page_move = Cell::new(None);
        let frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500.0, 150.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        let mut card_rects = [egui::Rect::NOTHING; 3];
                        for (index, rect) in card_rects.iter_mut().enumerate() {
                            *rect = ui.allocate_space(egui::vec2(100.0, 100.0)).1;
                            let response = page_card_response(ui, *rect, &index.to_string());
                            response.dnd_set_drag_payload(index);
                            if let Some(result) = page_card_drop(ui, &response, index, false) {
                                page_move.set(Some(result));
                            }
                        }
                        rects.set(card_rects);
                    });
                },
            )
        };
        frame(Vec::new()).drop_without_applying_deltas();
        let start = rects.get()[0].center();
        let target = rects.get()[2];
        let destination = egui::pos2(target.right() - 10.0, target.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(start), button(start, true)])
            .drop_without_applying_deltas();
        frame(vec![egui::Event::PointerMoved(
            start + egui::vec2(20.0, 0.0),
        )])
        .drop_without_applying_deltas();
        let output = frame(vec![egui::Event::PointerMoved(destination)]);
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::LineSegment { points, .. }
                if points[0].x == target.right() && points[1].x == target.right()
        )));
        output.drop_without_applying_deltas();
        frame(vec![button(destination, false)]).drop_without_applying_deltas();
        assert_eq!(page_move.get(), Some((0, 2)));
    }

    #[tokio::test]
    async fn editor_save_is_unavailable_while_a_dialog_is_open() {
        let directory = tempfile::tempdir().unwrap();
        let archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let mut app = CBZViewerApp::default();
        app.archive = Some(Arc::new(Mutex::new(archive)));
        app.mode = crate::modes::ReaderMode::ComicEditor;
        assert!(app.can_save_editor_changes());
        app.manifest_editor_state.exit_confirmation = true;
        assert!(!app.can_save_editor_changes());
    }

    #[tokio::test]
    async fn cancelling_navigation_confirmation_keeps_the_editor_draft() {
        let directory = tempfile::tempdir().unwrap();
        let archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let mut draft = archive.manifest.clone();
        draft.meta.title = "Unsaved title".into();
        let mut app = CBZViewerApp::default();
        app.archive = Some(Arc::new(Mutex::new(archive)));
        app.mode = crate::modes::ReaderMode::ComicEditor;
        app.pending_editor_navigation = Some(crate::modes::ReaderMode::Home);
        app.manifest_editor_state.draft = Some(draft);
        app.manifest_editor_state.dirty = true;
        app.manifest_editor_state.exit_confirmation = true;
        let ctx = egui::Context::default();
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 800.0),
                )),
                events: vec![key_event(egui::Key::Escape)],
                ..Default::default()
            },
            |ui| app.display_manifest_editor(ui),
        )
        .drop_without_applying_deltas();
        assert_eq!(app.mode, crate::modes::ReaderMode::ComicEditor);
        assert_eq!(app.pending_editor_navigation, None);
        assert!(!app.manifest_editor_state.has_open_dialog());
        assert!(app.manifest_editor_state.dirty);
        assert_eq!(
            app.manifest_editor_state.draft.as_ref().unwrap().meta.title,
            "Unsaved title"
        );
    }

    #[tokio::test]
    async fn save_request_persists_editor_draft_and_clean_save_is_noop() {
        let directory = tempfile::tempdir().unwrap();
        let mut archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let mut draft = archive.manifest.clone();
        draft.meta.title = "Shortcut saved title".into();
        let mut state = ManifestEditorState {
            draft: Some(draft),
            dirty: true,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let render = |archive: &mut ImageArchive, state: &mut ManifestEditorState| {
            let mut action = ManifestEditorAction::Continue;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut editor = ManifestEditor::new(
                        archive,
                        ReadingSettings::default(),
                        false,
                        false,
                        state,
                    );
                    action = futures::executor::block_on(editor.ui(ui)).unwrap();
                });
            })
            .drop_without_applying_deltas();
            action
        };
        state.request_save();
        assert!(matches!(
            render(&mut archive, &mut state),
            ManifestEditorAction::Saved
        ));
        assert!(!state.dirty);
        let reopened = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        assert_eq!(reopened.manifest.meta.title, "Shortcut saved title");
        state.request_save();
        assert!(matches!(
            render(&mut archive, &mut state),
            ManifestEditorAction::Continue
        ));
        assert!(!state.has_save_request());
    }

    #[tokio::test]
    async fn staged_page_renames_preserve_metadata_and_save_or_discard() {
        for zip in [false, true] {
            for save in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let path = if zip {
                    let path = directory.path().join("comic.cbz");
                    ZipImageArchive::create_from_path(&path).unwrap();
                    path
                } else {
                    directory.path().to_path_buf()
                };
                let mut archive = ImageArchive::process_with_web_cache(&path, false)
                    .await
                    .unwrap();
                let mut bytes = std::io::Cursor::new(Vec::new());
                DynamicImage::new_rgba8(2, 2)
                    .write_to(&mut bytes, image::ImageFormat::Png)
                    .unwrap();
                archive
                    .write_archive_asset("first.png", bytes.get_ref())
                    .await
                    .unwrap();
                archive
                    .write_archive_asset("second.png", bytes.get_ref())
                    .await
                    .unwrap();
                let mut draft = Manifest::default();
                draft.pages = vec![
                    PageMetadata {
                        filename: "first.png".into(),
                        title: "Cover".into(),
                        ..Default::default()
                    },
                    PageMetadata {
                        filename: "second.png".into(),
                        ..Default::default()
                    },
                ];
                draft.set_stitch(0, true).unwrap();
                archive.write_manifest(&draft).await.unwrap();
                let mut staged = Vec::new();
                let mut deleted = Vec::new();
                let mut removed = Vec::new();
                for bad_name in [
                    "../bad.png",
                    "second.png",
                    "new.jpg",
                    "first.png",
                    "bad\\file.png",
                ] {
                    assert!(
                        stage_page_rename(
                            &mut archive,
                            &mut draft,
                            "first.png",
                            bad_name,
                            &mut staged,
                            &mut deleted,
                            &mut removed
                        )
                        .await
                        .is_err()
                    );
                }
                assert!(staged.is_empty());
                assert!(
                    stage_page_rename(
                        &mut archive,
                        &mut draft,
                        "https://example.com/image.png",
                        "other.png",
                        &mut staged,
                        &mut deleted,
                        &mut removed,
                    )
                    .await
                    .is_err()
                );
                assert_eq!(
                    stage_page_rename(
                        &mut archive,
                        &mut draft,
                        "first.png",
                        "cover.png",
                        &mut staged,
                        &mut deleted,
                        &mut removed
                    )
                    .await
                    .unwrap(),
                    "cover.png"
                );
                assert_eq!(draft.pages[0].title, "Cover");
                assert_eq!(draft.stitches, vec![[1, 2]]);
                assert!(
                    archive
                        .read_archive_asset_sync("first.png")
                        .unwrap()
                        .is_some()
                );
                assert_eq!(
                    archive
                        .read_archive_asset_sync("cover.png")
                        .unwrap()
                        .unwrap(),
                    bytes.get_ref().as_slice()
                );
                assert_eq!(
                    stage_page_rename(
                        &mut archive,
                        &mut draft,
                        "cover.png",
                        "final.png",
                        &mut staged,
                        &mut deleted,
                        &mut removed,
                    )
                    .await
                    .unwrap(),
                    "final.png"
                );
                if save {
                    let mut editor = ComicEditor::new(&mut archive, &mut draft);
                    for source in &deleted {
                        if let Some(index) = editor
                            .manifest_mut()
                            .pages
                            .iter()
                            .position(|page| page.filename == *source)
                        {
                            editor.manifest_mut().remove_page(index);
                        }
                    }
                    editor.save().await.unwrap();
                    drop(editor);
                    cleanup_staged_assets(&mut archive, &draft, &staged, &removed)
                        .await
                        .unwrap();
                    let reopened = ImageArchive::process_with_web_cache(&path, false)
                        .await
                        .unwrap();
                    assert_eq!(reopened.manifest.pages[0].filename, "final.png");
                    assert_eq!(reopened.manifest.pages[0].title, "Cover");
                    assert_eq!(reopened.manifest.stitches, vec![[1, 2]]);
                    assert!(
                        reopened
                            .read_archive_asset_sync("first.png")
                            .unwrap()
                            .is_none()
                    );
                    assert!(
                        reopened
                            .read_archive_asset_sync("cover.png")
                            .unwrap()
                            .is_none()
                    );
                    assert!(
                        reopened
                            .read_archive_asset_sync("final.png")
                            .unwrap()
                            .is_some()
                    );
                } else {
                    for asset in &staged {
                        archive.remove_archive_asset(asset).await.unwrap();
                    }
                    let reopened = ImageArchive::process_with_web_cache(&path, false)
                        .await
                        .unwrap();
                    assert_eq!(reopened.manifest.pages[0].filename, "first.png");
                    assert!(
                        reopened
                            .read_archive_asset_sync("cover.png")
                            .unwrap()
                            .is_none()
                    );
                    assert!(
                        reopened
                            .read_archive_asset_sync("final.png")
                            .unwrap()
                            .is_none()
                    );
                    assert!(
                        reopened
                            .read_archive_asset_sync("first.png")
                            .unwrap()
                            .is_some()
                    );
                }
            }
        }
    }

    #[test]
    fn discarding_editor_state_isolates_inflight_preview_results() {
        let mut state = ManifestEditorState::default();
        let old_previews = state.previews.clone();
        let old_loading = state.loading_previews.clone();
        state.discard();
        old_previews.lock().unwrap().put(
            "page.png".to_owned(),
            Ok(Arc::new(DynamicImage::new_rgba8(1, 1))),
        );
        old_loading.lock().unwrap().insert("page.png".to_owned());
        assert!(state.previews.lock().unwrap().is_empty());
        assert!(state.loading_previews.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn preview_reads_are_independent_of_the_editor_archive_lock() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page.png");
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        tokio::fs::write(&path, bytes.get_ref()).await.unwrap();
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let guard = archive.lock().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let archive_path = directory.path().to_path_buf();
        let worker = std::thread::spawn(move || {
            sender
                .send(read_preview_bytes(&archive_path, "page.png"))
                .unwrap();
        });
        let result = receiver.recv_timeout(Duration::from_secs(2));
        drop(guard);
        worker.join().unwrap();
        assert_eq!(result.unwrap().unwrap(), bytes.into_inner());
    }

    #[tokio::test]
    async fn preview_reads_staged_zip_pages_without_using_the_editor_archive() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("comic.cbz");
        comic_archive::editor::create_cbz(&path).unwrap();
        let mut archive = ImageArchive::process_with_web_cache(&path, false)
            .await
            .unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        archive
            .backend
            .write_archive_asset_sync("staged.png", bytes.get_ref())
            .unwrap();
        assert_eq!(
            read_preview_bytes(&path, "staged.png").unwrap(),
            bytes.into_inner()
        );
    }

    #[tokio::test]
    async fn editor_reconciles_externally_added_pages_after_refresh_interval() {
        let directory = tempfile::tempdir().unwrap();
        let mut archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let ctx = egui::Context::default();
        let mut state = ManifestEditorState::default();
        let frame = |archive: &mut ImageArchive, state: &mut ManifestEditorState| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut editor = ManifestEditor::new(
                        archive,
                        ReadingSettings::default(),
                        false,
                        false,
                        state,
                    );
                    futures::executor::block_on(editor.ui(ui)).unwrap();
                });
            })
            .drop_without_applying_deltas();
        };
        frame(&mut archive, &mut state);
        std::fs::write(directory.path().join("new.png"), b"image").unwrap();
        frame(&mut archive, &mut state);
        assert!(state.draft.as_ref().unwrap().pages.is_empty());
        state.next_page_sync = Instant::now();
        frame(&mut archive, &mut state);
        assert_eq!(state.draft.as_ref().unwrap().pages[0].filename, "new.png");
        assert!(state.dirty);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn editor_remains_interactive_while_remote_preview_is_loading() {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/page.png", listener.local_addr().unwrap());
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "preview request did not connect");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("preview server failed: {error}"),
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            {
                let mut reader = std::io::BufReader::new(&mut stream);
                loop {
                    let mut line = String::new();
                    let count = reader.read_line(&mut line).unwrap();
                    assert!(count > 0, "preview request ended before its headers");
                    if line == "\r\n" {
                        break;
                    }
                }
            }
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let mut image = std::io::Cursor::new(Vec::new());
            DynamicImage::new_rgba8(2, 2)
                .write_to(&mut image, image::ImageFormat::Png)
                .unwrap();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                image.get_ref().len()
            )
            .unwrap();
            stream.write_all(image.get_ref()).unwrap();
        });

        let directory = tempfile::tempdir().unwrap();
        let mut archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        archive.manifest.pages.push(PageMetadata {
            filename: url.clone(),
            ..Default::default()
        });
        let ctx = egui::Context::default();
        let mut state = ManifestEditorState::default();
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let mut editor = ManifestEditor::new(
                            &mut archive,
                            ReadingSettings::default(),
                            false,
                            false,
                            &mut state,
                        );
                        futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        frame(vec![]);
        let started = started_rx.recv_timeout(Duration::from_secs(5));
        if started.is_ok() {
            frame(vec![key_event(egui::Key::ArrowRight)]);
        }
        drop(frame);
        release_tx.send(()).ok();
        server.join().unwrap();
        assert!(started.is_ok(), "preview request did not start");
        assert_eq!(state.selected_page.as_deref(), Some(url.as_str()));
    }

    #[test]
    fn remote_preview_uses_stored_image_without_modifying_archive() {
        let directory = tempfile::tempdir().unwrap();
        let source = "https://example.invalid/page.png";
        let snapshot = directory.path().join(remote_page_snapshot_path(source));
        std::fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        std::fs::write(&snapshot, bytes.get_ref()).unwrap();
        assert_eq!(
            read_preview_bytes(directory.path(), source).unwrap(),
            bytes.into_inner()
        );
        assert!(
            !directory
                .path()
                .join(remote_page_thumbnail_path(source))
                .exists()
        );
    }

    #[derive(Debug)]
    struct TestDroppedFile {
        path: std::path::PathBuf,
        bytes: Result<Vec<u8>, String>,
    }

    impl egui::DroppedFile for TestDroppedFile {
        fn path(&self) -> &std::path::Path {
            &self.path
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            self.bytes.clone()
        }
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn page_grid_shortcuts_navigate_visible_pages_and_request_deletion() {
        let manifest = Manifest {
            pages: (0..6)
                .map(|index| PageMetadata {
                    filename: format!("{index}.png"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let visible = [0, 2, 3, 5];
        let mut selected = None;
        let run = |key, selected: &mut Option<String>, rtl, blocked, focused| {
            let ctx = egui::Context::default();
            ctx.begin_pass(egui::RawInput {
                events: vec![key_event(key)],
                ..Default::default()
            });
            if focused {
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("text")));
            }
            let result =
                handle_page_grid_input(&ctx, &manifest, &visible, selected, 2, rtl, blocked);
            ctx.end_pass().drop_without_applying_deltas();
            result
        };

        assert_eq!(
            run(egui::Key::ArrowRight, &mut selected, false, false, false),
            (Some(0), None)
        );
        assert_eq!(selected.as_deref(), Some("0.png"));
        assert_eq!(
            run(egui::Key::ArrowRight, &mut selected, false, false, false),
            (Some(1), None)
        );
        assert_eq!(selected.as_deref(), Some("2.png"));
        assert_eq!(
            run(egui::Key::ArrowDown, &mut selected, false, false, false),
            (Some(3), None)
        );
        assert_eq!(selected.as_deref(), Some("5.png"));
        assert_eq!(
            run(egui::Key::ArrowUp, &mut selected, false, false, false),
            (Some(1), None)
        );
        assert_eq!(
            run(egui::Key::ArrowLeft, &mut selected, true, false, false),
            (None, None)
        );
        assert_eq!(
            run(egui::Key::ArrowRight, &mut selected, true, false, false),
            (Some(0), None)
        );
        assert_eq!(
            run(egui::Key::Delete, &mut selected, false, false, false),
            (None, Some((0, PageEditAction::Delete)))
        );
        assert_eq!(
            run(egui::Key::Enter, &mut selected, false, false, false),
            (None, Some((0, PageEditAction::Inspect)))
        );
        assert_eq!(
            run(egui::Key::Enter, &mut selected, false, true, false),
            (None, None)
        );
        assert_eq!(
            run(egui::Key::Enter, &mut selected, false, false, true),
            (None, None)
        );
        assert_eq!(
            run(egui::Key::Delete, &mut selected, false, true, false),
            (None, None)
        );
        assert_eq!(
            run(egui::Key::Delete, &mut selected, false, false, true),
            (None, None)
        );
        selected = Some("1.png".into());
        assert_eq!(
            run(egui::Key::Delete, &mut selected, false, false, false),
            (None, None)
        );
        assert_eq!(
            run(egui::Key::Enter, &mut selected, false, false, false),
            (None, None)
        );
    }

    #[test]
    fn inspect_uses_remapped_select_key_and_draft_stitch_order() {
        let manifest = Manifest {
            pages: ["third.png", "first.png", "second.png"]
                .into_iter()
                .map(|filename| PageMetadata {
                    filename: filename.into(),
                    ..Default::default()
                })
                .collect(),
            stitches: vec![[1, 2]],
            ..Default::default()
        };
        assert_eq!(
            inspection_sources(&manifest, "first.png"),
            ("third.png".into(), Some("first.png".into()))
        );
        assert_eq!(
            inspection_sources(&manifest, "third.png"),
            ("third.png".into(), Some("first.png".into()))
        );
        assert_eq!(
            inspection_sources(&manifest, "second.png"),
            ("second.png".into(), None)
        );

        let mut controls = crate::controls::Controls::default();
        controls
            .assign(
                crate::controls::ControlAction::Select,
                egui::Key::I,
                egui::Modifiers::NONE,
            )
            .unwrap();
        let ctx = egui::Context::default();
        crate::controls::set_context_controls(&ctx, &controls);
        let mut selected = Some("first.png".into());
        ctx.run_pass(
            egui::RawInput {
                events: vec![key_event(egui::Key::I)],
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    handle_page_grid_input(
                        ctx,
                        &manifest,
                        &[0, 1, 2],
                        &mut selected,
                        2,
                        false,
                        false
                    ),
                    (None, Some((1, PageEditAction::Inspect)))
                )
            },
        )
        .drop_without_applying_deltas();
    }

    #[tokio::test]
    async fn enter_inspects_selected_page_through_editor_ui() {
        let directory = tempfile::tempdir().unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        tokio::fs::write(directory.path().join("page.png"), bytes.get_ref())
            .await
            .unwrap();
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let mut state = ManifestEditorState::default();
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let mut action = ManifestEditorAction::Continue;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let mut guard = archive.lock().unwrap();
                        let mut editor = ManifestEditor::new(
                            &mut guard,
                            ReadingSettings::default(),
                            false,
                            false,
                            &mut state,
                        );
                        action = futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
            action
        };
        frame(vec![]);
        frame(vec![key_event(egui::Key::ArrowRight)]);
        assert!(matches!(
            frame(vec![key_event(egui::Key::Enter)]),
            ManifestEditorAction::Inspect(first, None) if first == "page.png"
        ));
    }

    #[tokio::test]
    async fn page_grid_keys_update_editor_and_open_delete_confirmation() {
        let directory = tempfile::tempdir().unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        for name in ["first.png", "second.png"] {
            tokio::fs::write(directory.path().join(name), bytes.get_ref())
                .await
                .unwrap();
        }
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let ctx = egui::Context::default();
        let mut controls = crate::controls::Controls::default();
        controls
            .assign(
                crate::controls::ControlAction::Right,
                egui::Key::U,
                egui::Modifiers::NONE,
            )
            .unwrap();
        crate::controls::set_context_controls(&ctx, &controls);
        let mut state = ManifestEditorState::default();
        let reading = ReadingSettings {
            dual_page_mode: false,
            spread_mode: SpreadMode::Aligned,
            spread_alignment: SpreadAlignment::Pages2And3,
            right_to_left: Some(false),
        };
        let mut frame = |events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |root_ui| {
                    egui::CentralPanel::default().show(root_ui, |ui| {
                        let mut archive_guard = archive.lock().unwrap();
                        let mut editor = ManifestEditor::new(
                            &mut archive_guard,
                            reading,
                            false,
                            false,
                            &mut state,
                        );
                        futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        frame(vec![]);
        frame(vec![key_event(egui::Key::L)]);
        frame(vec![key_event(egui::Key::U)]);
        frame(vec![key_event(egui::Key::U)]);
        frame(vec![key_event(egui::Key::Delete)]);
        frame(vec![key_event(egui::Key::ArrowLeft)]);
        drop(frame);

        assert_eq!(state.selected_page.as_deref(), Some("second.png"));
        assert_eq!(state.delete_confirmation.as_deref(), Some("second.png"));
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 2);
    }

    #[tokio::test]
    async fn deleting_pages_selects_previous_or_first_remaining_page() {
        let directory = tempfile::tempdir().unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        for name in ["first.png", "second.png", "third.png"] {
            tokio::fs::write(directory.path().join(name), bytes.get_ref())
                .await
                .unwrap();
        }
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let ctx = egui::Context::default();
        let mut state = ManifestEditorState::default();
        let frame = |state: &mut ManifestEditorState, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let mut guard = archive.lock().unwrap();
                        let mut editor = ManifestEditor::new(
                            &mut guard,
                            ReadingSettings::default(),
                            false,
                            false,
                            state,
                        );
                        futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        frame(&mut state, vec![]);
        state.selected_page = Some("second.png".into());
        state.delete_confirmation = Some("second.png".into());
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert_eq!(state.selected_page.as_deref(), Some("first.png"));
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 2);

        state.delete_confirmation = Some("first.png".into());
        let mut release = key_event(egui::Key::Enter);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        frame(&mut state, vec![release]);
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert_eq!(state.selected_page.as_deref(), Some("third.png"));
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 1);

        state.delete_confirmation = Some("third.png".into());
        frame(&mut state, vec![key_event(egui::Key::Escape)]);
        assert_eq!(state.selected_page.as_deref(), Some("third.png"));
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 1);
        state.delete_confirmation = Some("third.png".into());
        let mut release = key_event(egui::Key::Enter);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        frame(&mut state, vec![release]);
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert_eq!(state.selected_page, None);
        assert!(state.draft.as_ref().unwrap().pages.is_empty());
        assert_eq!(
            state.pending_deleted_pages,
            vec!["second.png", "first.png", "third.png"]
        );
        assert!(directory.path().join("first.png").exists());
    }

    #[tokio::test]
    async fn enter_confirms_deletion_only_after_the_dialog_is_open() {
        let directory = tempfile::tempdir().unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        tokio::fs::write(directory.path().join("page.png"), bytes.get_ref())
            .await
            .unwrap();
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let ctx = egui::Context::default();
        let mut controls = crate::controls::Controls::default();
        controls
            .assign(
                crate::controls::ControlAction::Select,
                egui::Key::I,
                egui::Modifiers::NONE,
            )
            .unwrap();
        controls
            .assign(
                crate::controls::ControlAction::DeletePage,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            )
            .unwrap();
        crate::controls::set_context_controls(&ctx, &controls);
        let mut state = ManifestEditorState::default();
        let frame = |state: &mut ManifestEditorState, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let mut guard = archive.lock().unwrap();
                        let mut editor = ManifestEditor::new(
                            &mut guard,
                            ReadingSettings::default(),
                            false,
                            false,
                            state,
                        );
                        futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        frame(&mut state, vec![]);
        frame(&mut state, vec![key_event(egui::Key::ArrowRight)]);
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert_eq!(state.delete_confirmation.as_deref(), Some("page.png"));
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 1);
        frame(&mut state, vec![key_event(egui::Key::Escape)]);
        assert!(state.delete_confirmation.is_none());
        assert_eq!(state.draft.as_ref().unwrap().pages.len(), 1);
        let mut release = key_event(egui::Key::Enter);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        frame(&mut state, vec![release]);
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert_eq!(state.delete_confirmation.as_deref(), Some("page.png"));
        let mut release = key_event(egui::Key::Enter);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        frame(&mut state, vec![release]);
        frame(&mut state, vec![key_event(egui::Key::Enter)]);
        assert!(state.delete_confirmation.is_none());
        assert!(state.draft.as_ref().unwrap().pages.is_empty());
        assert!(state.dirty);
        assert_eq!(state.pending_deleted_pages, vec!["page.png"]);
        assert!(directory.path().join("page.png").exists());
    }

    #[tokio::test]
    async fn enter_confirms_conversion_and_escape_cancels() {
        let directory = tempfile::tempdir().unwrap();
        let archive = Arc::new(Mutex::new(
            ImageArchive::process_with_web_cache(directory.path(), false)
                .await
                .unwrap(),
        ));
        let ctx = egui::Context::default();
        let mut state = ManifestEditorState {
            conversion_confirmation: true,
            ..Default::default()
        };
        let frame = |state: &mut ManifestEditorState, events| {
            let mut action = ManifestEditorAction::Continue;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1800.0, 1800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let mut guard = archive.lock().unwrap();
                        let mut editor = ManifestEditor::new(
                            &mut guard,
                            ReadingSettings::default(),
                            false,
                            true,
                            state,
                        );
                        action = futures::executor::block_on(editor.ui(ui)).unwrap();
                    });
                },
            )
            .drop_without_applying_deltas();
            action
        };
        assert!(matches!(
            frame(&mut state, vec![key_event(egui::Key::Escape)]),
            ManifestEditorAction::Continue
        ));
        assert!(!state.conversion_confirmation);
        state.conversion_confirmation = true;
        assert!(matches!(
            frame(&mut state, vec![key_event(egui::Key::Enter)]),
            ManifestEditorAction::Convert
        ));
        assert!(!state.conversion_confirmation);
    }

    #[test]
    fn confirmation_enter_ignores_repeats_modifiers_and_text_focus() {
        let check = |event: egui::Event, focused| {
            let ctx = egui::Context::default();
            ctx.begin_pass(egui::RawInput {
                events: vec![event],
                ..Default::default()
            });
            if focused {
                let id = egui::Id::unique("confirmation-text");
                egui::text_edit::TextEditState::default().store(&ctx, id);
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
            let confirmed = confirmation_enter_pressed(&ctx);
            ctx.end_pass().drop_without_applying_deltas();
            confirmed
        };
        assert!(check(key_event(egui::Key::Enter), false));
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput {
            events: vec![key_event(egui::Key::Enter)],
            ..Default::default()
        });
        ctx.end_pass().drop_without_applying_deltas();
        ctx.begin_pass(egui::RawInput {
            events: vec![key_event(egui::Key::Enter)],
            ..Default::default()
        });
        assert!(!confirmation_enter_pressed(&ctx));
        ctx.end_pass().drop_without_applying_deltas();
        let mut modified = key_event(egui::Key::Enter);
        if let egui::Event::Key { modifiers, .. } = &mut modified {
            *modifiers = egui::Modifiers::SHIFT;
        }
        assert!(!check(modified, false));
        assert!(!check(key_event(egui::Key::Enter), true));
    }

    #[tokio::test]
    async fn dropped_pages_import_files_and_bytes_report_errors_and_save() {
        let directory = tempfile::tempdir().unwrap();
        let archive_path = directory.path().join("comic.cbz");
        comic_archive::editor::create_cbz(&archive_path).unwrap();
        let mut archive = ImageArchive::process_with_web_cache(&archive_path, false)
            .await
            .unwrap();
        let mut draft = archive.manifest.clone();
        let mut image_bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut image_bytes, image::ImageFormat::Png)
            .unwrap();
        let image_bytes = image_bytes.into_inner();
        let image_path = directory.path().join("page.png");
        tokio::fs::write(&image_path, &image_bytes).await.unwrap();

        let mut staged = Vec::new();
        let mut selected = None;
        let mut dirty = false;
        let mut editor = ComicEditor::new(&mut archive, &mut draft);
        let errors = import_dropped_pages(
            &mut editor,
            vec![
                Arc::new(TestDroppedFile {
                    path: image_path,
                    bytes: Ok(image_bytes.clone()),
                }),
                Arc::new(TestDroppedFile {
                    path: "broken.png".into(),
                    bytes: Ok(b"not an image".to_vec()),
                }),
                Arc::new(TestDroppedFile {
                    path: "memory.png".into(),
                    bytes: Ok(image_bytes),
                }),
                Arc::new(TestDroppedFile {
                    path: "missing".into(),
                    bytes: Err("No file data was provided".into()),
                }),
            ],
            &mut staged,
            &mut selected,
            &mut dirty,
        )
        .await;

        assert_eq!(errors.len(), 2);
        assert!(errors[0].contains("broken.png"));
        assert!(errors[1].contains("missing"));
        assert_eq!(staged, vec!["page_0001.png", "page_0002.png"]);
        assert_eq!(selected.as_deref(), Some("page_0002.png"));
        assert!(dirty);
        editor.save().await.unwrap();
        let reopened = ImageArchive::process_with_web_cache(&archive_path, false)
            .await
            .unwrap();
        assert_eq!(reopened.list_images(), staged);
        assert_eq!(reopened.manifest.pages.len(), 2);
    }

    #[test]
    fn enabling_page_stitch_turns_on_custom_dual_page_mode() {
        let mut reading = ReadingSettings {
            dual_page_mode: false,
            spread_mode: SpreadMode::Aligned,
            spread_alignment: SpreadAlignment::Pages2And3,
            right_to_left: Some(true),
        };

        enable_custom_spread_mode(&mut reading);

        assert!(reading.dual_page_mode);
        assert_eq!(reading.spread_mode, SpreadMode::Custom);
        assert_eq!(reading.spread_alignment, SpreadAlignment::Pages2And3);
        assert_eq!(reading.right_to_left, Some(true));
    }

    #[test]
    fn page_card_click_selects_over_noninteractive_content() {
        let context = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        let card_size = egui::vec2(142.0, 190.0);
        let card_rect = Cell::new(egui::Rect::NOTHING);
        let selected = Cell::new(false);
        let frame = |events| {
            context
                .run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen_rect),
                        events,
                        ..Default::default()
                    },
                    |root_ui| {
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            let rect = ui.allocate_space(card_size).1;
                            card_rect.set(rect);
                            ui.put(rect, egui::Label::new("page preview"));
                            let response = page_card_response(ui, rect, "001.png");
                            if page_card_clicked(ui, rect, &response) {
                                selected.set(true);
                            }
                        });
                    },
                )
                .drop_without_applying_deltas();
        };

        frame(Vec::new());
        let card_pos = card_rect.get().center();
        frame(vec![
            egui::Event::PointerMoved(card_pos),
            egui::Event::PointerButton {
                pos: card_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(vec![
            egui::Event::PointerMoved(card_pos),
            egui::Event::PointerButton {
                pos: card_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);

        assert!(selected.get());
    }

    #[test]
    fn add_page_button_selects_local_image_picker_action() {
        let context = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 100.0));
        let add_action = Cell::new(None);
        let button_rect = Cell::new(egui::Rect::NOTHING);
        let frame = |events, capture_button: bool| {
            context
                .run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen_rect),
                        events,
                        ..Default::default()
                    },
                    |root_ui| {
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            if capture_button {
                                ui.horizontal(|ui| {
                                    button_rect
                                        .set(ui.button(AddPageAction::LocalImages.label()).rect);
                                });
                            } else {
                                add_action.set(draw_add_page_buttons(ui));
                            }
                        });
                    },
                )
                .drop_without_applying_deltas();
        };

        frame(Vec::new(), true);
        let click_position = button_rect.get().center();
        frame(
            vec![
                egui::Event::PointerMoved(click_position),
                egui::Event::PointerButton {
                    pos: click_position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        frame(
            vec![
                egui::Event::PointerMoved(click_position),
                egui::Event::PointerButton {
                    pos: click_position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );

        assert!(matches!(add_action.get(), Some(AddPageAction::LocalImages)));
    }

    #[test]
    fn click_outside_card_does_not_select_page() {
        let context = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        let card_size = egui::vec2(142.0, 190.0);
        let card_rect = Cell::new(egui::Rect::NOTHING);
        let button_rect = Cell::new(egui::Rect::NOTHING);
        let selected = Cell::new(false);
        let frame = |events| {
            context
                .run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen_rect),
                        events,
                        ..Default::default()
                    },
                    |root_ui| {
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            let rect = ui.allocate_space(card_size).1;
                            card_rect.set(rect);
                            ui.put(rect, egui::Label::new("page preview"));
                            let response = page_card_response(ui, rect, "001.png");
                            button_rect.set(ui.button("Stitch Next").rect);
                            if page_card_clicked(ui, rect, &response) {
                                selected.set(true);
                            }
                        });
                    },
                )
                .drop_without_applying_deltas();
        };

        frame(Vec::new());
        let click_position = button_rect.get().center();
        assert!(!card_rect.get().contains(click_position));
        frame(vec![
            egui::Event::PointerMoved(click_position),
            egui::Event::PointerButton {
                pos: click_position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(vec![
            egui::Event::PointerMoved(click_position),
            egui::Event::PointerButton {
                pos: click_position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);

        assert!(!selected.get());
    }

    #[test]
    fn raw_click_fallback_activates_button_under_overlapping_widget() {
        let context = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        let button_size = egui::vec2(142.0, 190.0);
        let button_rect = Cell::new(egui::Rect::NOTHING);
        let activated = Cell::new(false);
        let frame = |events| {
            context
                .run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen_rect),
                        events,
                        ..Default::default()
                    },
                    |root_ui| {
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            let rect = ui.allocate_space(button_size).1;
                            let response = ui
                                .put(rect, egui::Button::new("Delete Page").min_size(button_size));
                            ui.put(rect, egui::Button::new("overlap").min_size(button_size));
                            button_rect.set(response.rect);
                            if response_clicked_or_pointer_clicked(ui, &response) {
                                activated.set(true);
                            }
                        });
                    },
                )
                .drop_without_applying_deltas();
        };

        frame(Vec::new());
        let click_position = button_rect.get().center();
        frame(vec![
            egui::Event::PointerMoved(click_position),
            egui::Event::PointerButton {
                pos: click_position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(vec![
            egui::Event::PointerMoved(click_position),
            egui::Event::PointerButton {
                pos: click_position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);

        assert!(activated.get());
    }
}
