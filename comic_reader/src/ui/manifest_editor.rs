//! Full-page editor for comic metadata, reading preferences, page order, and notes.

use crate::prelude::*;
use std::collections::{HashMap, HashSet};

pub struct ManifestEditorState {
    draft: Option<Manifest>,
    selected_page: Option<String>,
    page_filter: String,
    url_dialog: Option<PageUrlAction>,
    url_input: String,
    dirty: bool,
    previews: Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>,
    loading_previews: Arc<Mutex<HashSet<String>>>,
    preview_textures: HashMap<String, TextureHandle>,
}

impl Default for ManifestEditorState {
    fn default() -> Self {
        Self {
            draft: None,
            selected_page: None,
            page_filter: String::new(),
            url_dialog: None,
            url_input: String::new(),
            dirty: false,
            previews: Arc::new(Mutex::new(HashMap::new())),
            loading_previews: Arc::new(Mutex::new(HashSet::new())),
            preview_textures: HashMap::new(),
        }
    }
}

pub enum ManifestEditorAction {
    Continue,
    Saved,
    Exit,
}

#[derive(Clone, Copy)]
enum PageUrlAction {
    DownloadIntoComic,
    KeepRemote,
}

impl ManifestEditorState {
    pub fn discard(&mut self) {
        self.draft = None;
        self.selected_page = None;
        self.dirty = false;
    }
}

pub struct ManifestEditor<'a> {
    archive: &'a mut ImageArchive,
    preview_archive: Arc<Mutex<ImageArchive>>,
    default_reading: ReadingSettings,
    effective_right_to_left: bool,
    state: &'a mut ManifestEditorState,
}

impl<'a> ManifestEditor<'a> {
    pub fn new(
        archive: &'a mut ImageArchive,
        preview_archive: Arc<Mutex<ImageArchive>>,
        default_reading: ReadingSettings,
        effective_right_to_left: bool,
        state: &'a mut ManifestEditorState,
    ) -> Self {
        Self {
            archive,
            preview_archive,
            default_reading,
            effective_right_to_left,
            state,
        }
    }

    pub async fn ui(&mut self, ui: &mut Ui) -> Result<ManifestEditorAction, AppError> {
        if self.state.draft.is_none() {
            let filenames = self.archive.backend.list_images();
            self.archive.manifest.synchronize_pages(&filenames);
            self.state.selected_page = filenames.first().cloned();
            self.state.draft = Some(self.archive.manifest.clone());
            self.state.dirty = false;
        }
        let manifest = self.state.draft.as_mut().expect("draft initialized");
        let reading_right_to_left = manifest
            .reading
            .and_then(|reading| reading.right_to_left)
            .unwrap_or(self.effective_right_to_left);
        let mut available_filenames = self.archive.backend.list_images();
        for page in &manifest.pages {
            if crate::prelude::is_remote_source(&page.filename)
                && !available_filenames.contains(&page.filename)
            {
                available_filenames.push(page.filename.clone());
            }
        }
        manifest.synchronize_pages(&available_filenames);
        let mut saved = false;
        let mut discard = false;
        let mut exit = false;
        let mut request_local_page_picker = false;
        let mut url_submission = None;
        let mut store_locally_change = None;
        let mut refresh_local_copy = None;
        let mut actions_changed = false;

        ui.horizontal(|ui| {
            ui.heading("Edit Comic");
            ui.add_space(12.0);
            ui.label(format!("{} pages", manifest.pages.len()));
            if self.state.dirty {
                ui.label(egui::RichText::new("Unsaved changes").color(ui.visuals().warn_fg_color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Back to Reader").clicked() {
                    exit = true;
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
            });
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("comic_editor_content")
            .show(ui, |ui| {
                let mut changed = false;
                ui.columns(2, |columns| {
                    columns[0].group(|ui| {
                        ui.heading("Comic details");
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
                    &manifest.pages,
                );
                ui.group(|ui| {
                    ui.heading("Reading preferences");
                    let mut reading = manifest.reading.unwrap_or(self.default_reading);
                    changed |= ui
                        .checkbox(&mut reading.dual_page_mode, "Dual-page mode")
                        .changed();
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
                            changed |= ui
                                .radio_value(
                                    &mut reading.spread_mode,
                                    SpreadMode::Custom,
                                    "Custom",
                                )
                                .changed();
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
                                ui.label("Choose a page below to stitch it to the next page.");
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
                let mut requested_url_dialog = None;
                let pages_group = ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Pages");
                        ui.label(
                            "Drag cards to change reading order. Select a card to edit it; right-click to add pages.",
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.state.page_filter)
                                    .hint_text("Filter pages")
                                    .desired_width(180.0),
                            );
                        });
                    });
                    ui.separator();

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
                    let columns = ((ui.available_width() / 166.0).floor() as usize).max(1);
                    let page_rows = visible_pages.len().div_ceil(columns);
                    let mut visible_previews = HashSet::new();
                    let card_size = egui::vec2(142.0, 150.0);
                    egui::ScrollArea::vertical()
                        .id_salt("comic_editor_page_grid_scroll")
                        .max_height(420.0)
                        .auto_shrink([false, false])
                        .show_rows(ui, 166.0, page_rows, |ui, rows| {
                            egui::Grid::new("comic_editor_page_grid")
                                .num_columns(columns)
                                .spacing([8.0, 8.0])
                                .show(ui, |ui| {
                                    for row in rows {
                                        let row_start = row * columns;
                                        let row_end = ((row + 1) * columns).min(visible_pages.len());
                                        let positions: Vec<usize> = if reading_right_to_left {
                                            (row_start..row_end).rev().collect()
                                        } else {
                                            (row_start..row_end).collect()
                                        };
                                        for position in positions {
                                            let index = visible_pages[position];
                                            let page = &manifest.pages[index];
                                            let filename = page.filename.clone();
                                            let selected = self.state.selected_page.as_deref()
                                                == Some(filename.as_str());
                                            let stitch_number = if custom_stitching_enabled {
                                                if custom_spreads.has_pair_start(index) {
                                                    Some(1)
                                                } else if index > 0
                                                    && custom_spreads
                                                        .has_pair_start(index - 1)
                                                {
                                                    Some(2)
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            let frame = egui::Frame::group(ui.style());
                                            let (drop_response, payload) =
                                                ui.dnd_drop_zone::<usize, _>(frame, |ui| {
                                                    let mut draw_card = |ui: &mut Ui| {
                                                        let card_rect = egui::Rect::from_min_size(
                                                            ui.cursor().min,
                                                            card_size,
                                                        );
                                                        if selected {
                                                            ui.painter().rect_filled(
                                                                card_rect,
                                                                4.0,
                                                                ui.visuals().selection.bg_fill,
                                                            );
                                                            ui.painter().rect_stroke(
                                                                card_rect,
                                                                4.0,
                                                                egui::Stroke::new(
                                                                    2.0_f32,
                                                                    ui.visuals()
                                                                        .selection
                                                                        .stroke
                                                                        .color,
                                                                ),
                                                                egui::StrokeKind::Inside,
                                                            );
                                                        }
                                                        ui.allocate_ui_with_layout(
                                                            card_size,
                                                            egui::Layout::top_down(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.set_max_width(card_size.x);
                                                                ui.vertical_centered(|ui| {
                                                                    let preview_rect = draw_page_preview(
                                                                        ui,
                                                                        &mut self
                                                                            .state
                                                                            .preview_textures,
                                                                        &self.state.previews,
                                                                        &self.state
                                                                            .loading_previews,
                                                                        self.preview_archive
                                                                            .clone(),
                                                                        &filename,
                                                                        ui.ctx().clone(),
                                                                        &mut visible_previews,
                                                                    );
                                                                    if let Some(number) = stitch_number {
                                                                        let center = preview_rect
                                                                            .left_top()
                                                                            + egui::vec2(
                                                                                11.0, 11.0,
                                                                            );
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
                                                                    ui.label(format!(
                                                                        "Page {:03}",
                                                                        index + 1
                                                                    ));
                                                                    ui.add(
                                                                        egui::Label::new(&filename)
                                                                            .truncate()
                                                                            .wrap_mode(
                                                                                egui::TextWrapMode::Truncate,
                                                                            ),
                                                                    );
                                                                    if !page.title.is_empty() {
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(
                                                                                    &page.title,
                                                                                )
                                                                                .small()
                                                                                .weak(),
                                                                            )
                                                                            .truncate(),
                                                                        );
                                                                    }
                                                                });
                                                            },
                                                        );
                                                    };
                                                    if selected {
                                                        ui.dnd_drag_source(
                                                            egui::Id::new((
                                                                "comic_page_drag",
                                                                &filename,
                                                            )),
                                                            index,
                                                            draw_card,
                                                        );
                                                    } else {
                                                        draw_card(ui);
                                                    }
                                                });
                                            if !selected
                                                && ui
                                                    .interact(
                                                        drop_response.response.rect,
                                                        ui.id().with((
                                                            "comic_page_select",
                                                            &filename,
                                                        )),
                                                        egui::Sense::click(),
                                                    )
                                                    .clicked()
                                            {
                                                self.state.selected_page = Some(filename.clone());
                                            }
                                            if let Some(from) = payload
                                                && *from != index
                                            {
                                                drop_move = Some((*from, index));
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                    self.state
                        .preview_textures
                        .retain(|filename, _| visible_previews.contains(filename));
                    self.state
                        .previews
                        .lock()
                        .unwrap()
                        .retain(|filename, _| visible_previews.contains(filename));

                    if let Some((from, to)) = drop_move
                        && from < manifest.pages.len()
                        && to < manifest.pages.len()
                    {
                        let page = manifest.pages.remove(from);
                        manifest.pages.insert(to, page);
                        changed = true;
                    }

                    if let Some(selected_filename) = self.state.selected_page.as_deref()
                        && let Some(page_index) = manifest
                            .pages
                            .iter()
                            .position(|page| page.filename == selected_filename)
                    {
                        let page_number = page_index + 1;
                        let stitched_with_previous = page_index > 0
                            && manifest.pages[page_index - 1].stitch_with_next;
                        let has_next_page = page_index + 1 < manifest.pages.len();
                        let page = &mut manifest.pages[page_index];
                        ui.separator();
                        ui.heading(format!("Page {page_number} · {}", page.filename));
                        if crate::prelude::is_remote_source(&page.filename) {
                            let source = page.filename.clone();
                            if ui
                                .checkbox(&mut page.store_locally, "Store local copy in comic")
                                .changed()
                            {
                                store_locally_change =
                                    Some((source.clone(), page.store_locally));
                                changed = true;
                            }
                            if page.store_locally && ui.button("Refresh local copy").clicked() {
                                refresh_local_copy = Some(source);
                            }
                        }
                        if stitched_with_previous {
                            if page.stitch_with_next {
                                changed |= ui
                                    .checkbox(
                                    &mut page.stitch_with_next,
                                    "Stitch this page to the next page",
                                    )
                                    .changed();
                                ui.small("Uncheck this to remove the overlapping pair.");
                            } else {
                                ui.add_enabled(
                                    false,
                                    egui::Checkbox::new(
                                        &mut page.stitch_with_next,
                                        "Stitch this page to the next page",
                                    ),
                                );
                                ui.small("This page is already stitched to the previous page.");
                            }
                        } else if has_next_page || page.stitch_with_next {
                            changed |= ui
                                .checkbox(
                                    &mut page.stitch_with_next,
                                    "Stitch this page to the next page",
                                )
                                .changed();
                            if !has_next_page {
                                ui.small("There is no following page; uncheck to remove this pair.");
                            }
                        } else {
                            ui.add_enabled(
                                false,
                                egui::Checkbox::new(
                                    &mut page.stitch_with_next,
                                    "Stitch this page to the next page",
                                ),
                            );
                            ui.small("There is no following page to stitch.");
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
                    }
                });

                pages_group.response.context_menu(|ui| {
                    if ui.button("New Page").clicked() {
                        request_local_page_picker = true;
                        ui.close_menu();
                    }
                    if ui.button("New Page from URL").clicked() {
                        requested_url_dialog = Some(PageUrlAction::DownloadIntoComic);
                        ui.close_menu();
                    }
                    if ui.button("Web Page").clicked() {
                        requested_url_dialog = Some(PageUrlAction::KeepRemote);
                        ui.close_menu();
                    }
                });
                if let Some(action) = requested_url_dialog {
                    self.state.url_dialog = Some(action);
                    self.state.url_input.clear();
                }

                self.state.dirty |= changed;
            });

        if let Some(action) = self.state.url_dialog {
            let mut submit = false;
            let mut cancel = false;
            let title = match action {
                PageUrlAction::DownloadIntoComic => "New Page from URL",
                PageUrlAction::KeepRemote => "Web Page",
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("Enter a direct HTTP(S) image URL.");
                    ui.text_edit_singleline(&mut self.state.url_input);
                    ui.horizontal(|ui| {
                        if ui.button("Add").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if submit {
                url_submission = Some((action, self.state.url_input.trim().to_owned()));
                self.state.url_dialog = None;
            } else if cancel {
                self.state.url_dialog = None;
            }
        }

        if discard {
            self.state.discard();
            return Ok(ManifestEditorAction::Exit);
        }

        if request_local_page_picker
            && let Some(paths) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
                .pick_files()
        {
            for path in paths {
                let bytes = tokio::fs::read(&path).await?;
                let extension = image_extension(&bytes)?;
                let filename = next_local_page_source(
                    manifest,
                    &self.archive.backend.list_images(),
                    &extension,
                );
                self.archive.write_archive_asset(&filename, &bytes).await?;
                manifest.pages.push(PageMetadata {
                    filename: filename.clone(),
                    ..PageMetadata::default()
                });
                self.state.selected_page = Some(filename);
                actions_changed = true;
            }
        }

        if let Some((action, url)) = url_submission {
            if !crate::prelude::is_remote_source(&url) {
                return Err(AppError::Other(
                    "Enter a valid HTTP or HTTPS image URL.".to_string(),
                ));
            }
            match action {
                PageUrlAction::KeepRemote => {
                    if manifest.pages.iter().any(|page| page.filename == url) {
                        return Err(AppError::Other(
                            "That URL is already listed as a comic page.".to_string(),
                        ));
                    }
                    manifest.pages.push(PageMetadata {
                        filename: url.clone(),
                        ..PageMetadata::default()
                    });
                    self.state.selected_page = Some(url);
                }
                PageUrlAction::DownloadIntoComic => {
                    let bytes = self.archive.read_image_by_name(&url).await?;
                    let extension = image_extension(&bytes)?;
                    let filename = next_local_page_source(
                        manifest,
                        &self.archive.backend.list_images(),
                        &extension,
                    );
                    self.archive.write_archive_asset(&filename, &bytes).await?;
                    manifest.pages.push(PageMetadata {
                        filename: filename.clone(),
                        ..PageMetadata::default()
                    });
                    self.state.selected_page = Some(filename);
                }
            }
            actions_changed = true;
        }

        if let Some((source, store_locally)) = store_locally_change
            && store_locally
        {
            let bytes = self.archive.read_image_by_name(&source).await?;
            image::load_from_memory(&bytes)?;
            self.archive
                .write_archive_asset(&crate::prelude::remote_page_snapshot_path(&source), &bytes)
                .await?;
            actions_changed = true;
        }

        if let Some(source) = refresh_local_copy {
            self.archive.clear_cached_image(&source)?;
            self.archive
                .remove_archive_asset(&crate::prelude::remote_page_snapshot_path(&source))
                .await?;
            self.archive
                .remove_archive_asset(&crate::prelude::remote_page_thumbnail_path(&source))
                .await?;
            let bytes = self.archive.read_image_by_name(&source).await?;
            image::load_from_memory(&bytes)?;
            self.archive
                .write_archive_asset(&crate::prelude::remote_page_snapshot_path(&source), &bytes)
                .await?;
            self.state.preview_textures.remove(&source);
            self.state
                .previews
                .lock()
                .map_err(|_| AppError::Other("Page preview cache was poisoned".to_string()))?
                .remove(&source);
        }

        self.state.dirty |= actions_changed;
        if saved {
            let snapshot_paths_to_remove = self
                .archive
                .manifest
                .pages
                .iter()
                .filter(|old_page| {
                    old_page.store_locally
                        && !manifest.pages.iter().any(|new_page| {
                            new_page.filename == old_page.filename && new_page.store_locally
                        })
                })
                .map(|page| crate::prelude::remote_page_snapshot_path(&page.filename))
                .collect::<Vec<_>>();
            self.archive.write_manifest(manifest).await?;
            self.archive.manifest = manifest.clone();
            for path in snapshot_paths_to_remove {
                self.archive.remove_archive_asset(&path).await?;
            }
            self.state.dirty = false;
            return Ok(ManifestEditorAction::Saved);
        }

        if exit {
            Ok(ManifestEditorAction::Exit)
        } else {
            Ok(ManifestEditorAction::Continue)
        }
    }
}

fn image_extension(bytes: &[u8]) -> Result<String, AppError> {
    image::load_from_memory(bytes)?;
    let format = image::guess_format(bytes)?;
    let extension = format
        .extensions_str()
        .first()
        .copied()
        .filter(|extension| matches!(*extension, "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp"))
        .ok_or_else(|| AppError::Other("The selected source is not a supported image.".into()))?;
    Ok(extension.to_string())
}

fn next_local_page_source(manifest: &Manifest, archive_sources: &[String], ext: &str) -> String {
    let mut index = 1;
    loop {
        let candidate = format!("page-{index:04}.{ext}");
        if !archive_sources.contains(&candidate)
            && !manifest.pages.iter().any(|page| page.filename == candidate)
        {
            return candidate;
        }
        index += 1;
    }
}

fn edit_text(ui: &mut Ui, label: &str, value: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed = ui
            .add(egui::TextEdit::singleline(value).desired_width(ui.available_width()))
            .changed();
    });
    changed
}

fn draw_page_preview(
    ui: &mut Ui,
    textures: &mut HashMap<String, TextureHandle>,
    previews: &Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>,
    loading: &Arc<Mutex<HashSet<String>>>,
    archive: Arc<Mutex<ImageArchive>>,
    filename: &str,
    ctx: Context,
    visible_previews: &mut HashSet<String>,
) -> egui::Rect {
    let rect = ui.allocate_space(egui::vec2(116.0, 76.0)).1;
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
            let result = tokio::task::spawn_blocking(move || {
                let mut archive = archive
                    .lock()
                    .map_err(|error| format!("Could not lock archive: {error}"))?;
                let bytes = archive
                    .generate_thumbnail_sync(&image_filename)
                    .map_err(|error| format!("Could not generate page thumbnail: {error}"))?;
                image::load_from_memory(&bytes)
                    .map(|image| image.thumbnail(116, 76))
                    .map_err(|error| format!("Could not decode page thumbnail: {error}"))
            })
            .await
            .map_err(|error| format!("Preview task failed: {error}"))
            .and_then(|result| result);
            previews.lock().unwrap().insert(filename.clone(), result);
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
                texture.size()[0] as f32,
                texture.size()[1] as f32,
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
                ui.id().with(("preview_error", filename)),
                egui::Sense::hover(),
            )
            .on_hover_text(error);
            rect
        }
        None => {
            ui.painter()
                .rect_filled(rect, 3.0, ui.visuals().widgets.noninteractive.bg_fill);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading preview…",
                egui::FontId::proportional(11.0),
                ui.visuals().weak_text_color(),
            );
            rect
        }
    }
}

fn edit_string_list(ui: &mut Ui, label: &str, values: &mut Vec<String>) -> bool {
    let mut text = values.join(", ");
    let changed = ui
        .horizontal(|ui| {
            ui.label(label);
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
