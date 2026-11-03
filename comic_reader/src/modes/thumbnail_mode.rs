use crate::prelude::*;

pub struct ThumbnailMode {
    pub(crate) thumbnail_cache: Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    pub(crate) thumb_semaphore: Arc<tokio::sync::Semaphore>,
}

impl Default for ThumbnailMode {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbnailMode {
    pub(crate) fn new() -> Self {
        Self {
            thumbnail_cache: Arc::new(Mutex::new(std::collections::HashMap::new())),
            thumb_semaphore: Arc::new(tokio::sync::Semaphore::new(8)),
        }
    }
}

const GRID_BORDER: f32 = 8.0;
const GRID_EDGE_MARGIN: f32 = 24.0;
const MIN_THUMBNAIL_SIZE: f32 = 140.0;
const MIN_GRID_ZOOM: f32 = 0.5;
const MAX_GRID_ZOOM: f32 = 3.0;
const GRID_ZOOM_STEP: f32 = 1.2;
const GRID_ZOOM_ID: &str = "thumbnail_grid_zoom";
const GRID_SCROLL_ANCHOR_ID: &str = "thumbnail_grid_scroll_anchor";
const GRID_LOADING_ID: &str = "thumbnail_grid_loading";
const GRID_TEXTURE_CACHE_ID: &str = "thumbnail_grid_textures";

#[derive(Clone, Copy)]
struct GridScrollAnchor {
    page_idx: usize,
    top_in_viewport: f32,
}

#[derive(Default)]
struct GridTextureCache {
    archive_id: usize,
    textures: std::collections::HashMap<usize, CachedThumbnailTexture>,
}

#[derive(Clone)]
struct CachedThumbnailTexture {
    width: u32,
    height: u32,
    handle: egui::TextureHandle,
}

struct ThumbnailLoadingGuard {
    ctx: egui::Context,
    page_idx: usize,
}

impl Drop for ThumbnailLoadingGuard {
    fn drop(&mut self) {
        let loading_id = egui::Id::new(GRID_LOADING_ID);
        self.ctx.data_mut(|data| {
            let mut loading = data
                .get_temp::<HashSet<usize>>(loading_id)
                .unwrap_or_default();
            loading.remove(&self.page_idx);
            data.insert_temp(loading_id, loading);
        });
    }
}

struct GridLayout {
    columns: usize,
    thumbnail_size: u32,
}

impl GridLayout {
    fn new(available_width: f32, zoom: f32) -> Self {
        let min_thumbnail_size = MIN_THUMBNAIL_SIZE * zoom;
        let columns = ((available_width - 2.0 * GRID_EDGE_MARGIN - GRID_BORDER)
            / (min_thumbnail_size + GRID_BORDER))
            .floor()
            .max(1.0) as usize;
        let thumbnail_size =
            ((available_width - (columns as f32 + 1.0) * GRID_BORDER - 2.0 * GRID_EDGE_MARGIN)
                / columns as f32)
                .floor()
                .max(1.0) as u32;

        Self {
            columns,
            thumbnail_size,
        }
    }
}

impl CBZViewerApp {
    pub(crate) fn display_thumbnail_mode(&mut self, ctx: &egui::Context) {
        let archive_id = self
            .archive
            .as_ref()
            .map_or(0, |archive| Arc::as_ptr(archive) as usize);
        let textures = grid_texture_cache(ctx, archive_id);

        egui::CentralPanel::default().show(ctx, |ui| {
            let (zoom, zoom_changed) = update_grid_zoom(ctx);
            let layout = GridLayout::new(ui.available_width(), zoom);
            let should_scroll_to_selection = self.handle_thumbnail_grid_input(ctx, layout.columns);
            let pointer_moved = ctx.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            let total_pages = self.total_pages;
            let row_height = layout.thumbnail_size as f32 + GRID_BORDER;
            let row_height_without_spacing = row_height - ui.spacing().item_spacing.y;
            let row_count = total_pages.div_ceil(layout.columns);
            let previous_anchor = ctx.data(|data| {
                data.get_temp::<GridScrollAnchor>(egui::Id::new(GRID_SCROLL_ANCHOR_ID))
            });
            let scroll_offset = if should_scroll_to_selection {
                Some(
                    (self.current_page / layout.columns) as f32 * row_height
                        - (ui.available_height() - row_height) * 0.5,
                )
            } else if zoom_changed {
                previous_anchor
                    .filter(|anchor| anchor.page_idx == self.current_page)
                    .map(|anchor| {
                        (self.current_page / layout.columns) as f32 * row_height
                            - anchor.top_in_viewport
                    })
            } else {
                None
            };

            ui.add_space(GRID_EDGE_MARGIN);
            let scroll_area = egui::ScrollArea::vertical().id_salt("thumbnail_grid");
            let scroll_area = if let Some(offset) = scroll_offset {
                scroll_area.vertical_scroll_offset(offset.max(0.0))
            } else {
                scroll_area
            };
            let output = scroll_area.show_rows(
                ui,
                row_height_without_spacing,
                row_count,
                |ui, visible_rows| {
                    let visible_range = visible_rows.clone();
                    for row in visible_rows {
                        ui.horizontal(|ui| {
                            ui.add_space(GRID_EDGE_MARGIN);
                            let row_start = row * layout.columns;
                            let row_end = (row_start + layout.columns).min(total_pages);

                            for page_idx in row_start..row_end {
                                let rect = ui.allocate_space(egui::vec2(
                                    layout.thumbnail_size as f32,
                                    layout.thumbnail_size as f32,
                                ));
                                self.draw_thumbnail(
                                    ui,
                                    page_idx,
                                    rect.1,
                                    layout.thumbnail_size,
                                    pointer_moved,
                                    &textures,
                                );
                                ui.add_space(GRID_BORDER);
                            }

                            ui.add_space(GRID_EDGE_MARGIN);
                        });
                    }
                    visible_range
                },
            );
            let anchor = GridScrollAnchor {
                page_idx: self.current_page,
                top_in_viewport: (self.current_page / layout.columns) as f32 * row_height
                    - output.state.offset.y,
            };
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new(GRID_SCROLL_ANCHOR_ID), anchor);
            });
            let first_page = output.inner.start.saturating_sub(2) * layout.columns;
            let last_page = (output.inner.end + 2)
                .saturating_mul(layout.columns)
                .min(total_pages);
            self.thumbnail_mode
                .thumbnail_cache
                .lock()
                .unwrap()
                .retain(|page, _| (first_page..last_page).contains(page));
            textures
                .lock()
                .unwrap()
                .textures
                .retain(|page, _| (first_page..last_page).contains(page));
        });
    }

    fn handle_thumbnail_grid_input(&mut self, ctx: &egui::Context, columns: usize) -> bool {
        let (left, right, up, down, enter, space) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Space),
            )
        });

        if space {
            self.mode = ReaderMode::ImageView;
            return false;
        }
        if enter {
            self.mode = ReaderMode::ImageView;
            self.on_page_changed();
            return false;
        }

        let previous_page = self.current_page;
        if left || up {
            let step = if up { columns } else { 1 };
            self.current_page = self.current_page.saturating_sub(step);
        } else if right || down {
            let step = if down { columns } else { 1 };
            self.current_page = self
                .current_page
                .saturating_add(step)
                .min(self.total_pages.saturating_sub(1));
        }

        self.current_page != previous_page
    }

    fn draw_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        page_idx: usize,
        rect: egui::Rect,
        thumbnail_size: u32,
        pointer_moved: bool,
        textures: &Arc<Mutex<GridTextureCache>>,
    ) {
        if ui.is_rect_visible(rect) {
            self.ensure_thumbnail_loaded(page_idx, thumbnail_size, ui.ctx().clone());
        }

        if let Some(texture) = get_thumbnail_texture(
            ui.ctx(),
            textures,
            &self.thumbnail_mode.thumbnail_cache,
            page_idx,
        ) {
            let image_rect = fit_thumbnail_rect(
                rect,
                texture.width as f32,
                texture.height as f32,
                thumbnail_size as f32,
            );
            ui.painter().image(
                texture.handle.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            ui.put(rect, egui::Spinner::new());
        }

        let response = ui.interact(
            rect,
            ui.id().with(("thumbnail", page_idx)),
            egui::Sense::click(),
        );
        if pointer_moved && response.hovered() {
            self.current_page = page_idx;
        }

        if page_idx == self.current_page {
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(3.0_f32, egui::Color32::LIGHT_BLUE),
                egui::StrokeKind::Outside,
            );
        }
        draw_page_number(ui, rect, page_idx);

        if response.clicked() {
            self.current_page = page_idx;
            self.mode = ReaderMode::ImageView;
            self.on_page_changed();
        }
    }

    fn ensure_thumbnail_loaded(
        &mut self,
        page_idx: usize,
        thumbnail_size: u32,
        ctx: egui::Context,
    ) {
        {
            let cache = self.thumbnail_mode.thumbnail_cache.lock().unwrap();
            if cache.get(&page_idx).is_some_and(|thumbnail| {
                thumbnail.width().max(thumbnail.height()) >= thumbnail_size
            }) {
                return;
            }
        }

        let cached_image = self
            .image_lru
            .lock()
            .unwrap()
            .get(&page_idx)
            .and_then(|entry| match &entry.image {
                PageImage::Static(image) => Some(image.clone()),
                _ => None,
            });
        if let Some(image) = cached_image {
            if !mark_thumbnail_loading(&ctx, page_idx) {
                return;
            }
            let cache = self.thumbnail_mode.thumbnail_cache.clone();
            let load_ctx = ctx.clone();
            tokio::spawn(async move {
                let _loading_guard = ThumbnailLoadingGuard {
                    ctx: load_ctx.clone(),
                    page_idx,
                };
                let result = tokio::task::spawn_blocking(move || {
                    image.resize(
                        thumbnail_size,
                        thumbnail_size,
                        image::imageops::FilterType::Lanczos3,
                    )
                })
                .await;
                let Ok(thumbnail) = result else {
                    return;
                };
                cache.lock().unwrap().insert(page_idx, thumbnail);
                load_ctx.request_repaint();
            });
            return;
        }

        if self.loading_pages.lock().unwrap().contains(&page_idx) {
            return;
        }

        let filename = self
            .filenames
            .as_ref()
            .and_then(|filenames| filenames.get(page_idx).cloned());
        let Some(filename) = filename else {
            return;
        };

        let Some(archive) = self.archive.clone() else {
            return;
        };

        if !mark_thumbnail_loading(&ctx, page_idx) {
            return;
        }

        let cache = self.thumbnail_mode.thumbnail_cache.clone();
        let semaphore = self.thumbnail_mode.thumb_semaphore.clone();
        let image_lru = self.image_lru.clone();
        let is_web_archive = self.is_web_archive;
        let load_ctx = ctx.clone();
        tokio::spawn(async move {
            let _loading_guard = ThumbnailLoadingGuard {
                ctx: load_ctx.clone(),
                page_idx,
            };
            let Ok(_permit) = semaphore.acquire().await else {
                return;
            };
            let lru_filename = filename.clone();
            let result = tokio::task::spawn_blocking(move || {
                let image_data = {
                    let mut guard = archive.lock().unwrap();
                    guard.backend.read_image_by_name_sync(&filename).ok()?
                };
                let image = decode_thumbnail_image(&image_data)?;
                let thumbnail = image.resize(
                    thumbnail_size,
                    thumbnail_size,
                    image::imageops::FilterType::Lanczos3,
                );
                Some((image, thumbnail))
            })
            .await;
            let Ok(Some((image, thumbnail))) = result else {
                return;
            };

            if is_web_archive {
                use crate::cache::image_cache::LoadedPage;
                let mut lru = image_lru.lock().unwrap();
                lru.put(
                    page_idx,
                    LoadedPage {
                        image: PageImage::Static(image.clone()),
                        filename: lru_filename,
                        index: page_idx,
                    },
                );
            }

            cache.lock().unwrap().insert(page_idx, thumbnail);
            load_ctx.request_repaint();
        });
    }
}

fn grid_texture_cache(ctx: &egui::Context, archive_id: usize) -> Arc<Mutex<GridTextureCache>> {
    let cache_id = egui::Id::new(GRID_TEXTURE_CACHE_ID);
    let cache = ctx.data_mut(|data| {
        data.get_temp::<Arc<Mutex<GridTextureCache>>>(cache_id)
            .unwrap_or_else(|| {
                let cache = Arc::new(Mutex::new(GridTextureCache::default()));
                data.insert_temp(cache_id, cache.clone());
                cache
            })
    });

    let mut cache_guard = cache.lock().unwrap();
    if cache_guard.archive_id != archive_id {
        cache_guard.archive_id = archive_id;
        cache_guard.textures.clear();
    }
    drop(cache_guard);
    cache
}

fn get_thumbnail_texture(
    ctx: &egui::Context,
    textures: &Arc<Mutex<GridTextureCache>>,
    thumbnails: &Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    page_idx: usize,
) -> Option<CachedThumbnailTexture> {
    if let Some(texture) = textures.lock().unwrap().textures.get(&page_idx).cloned() {
        let is_current = thumbnails
            .lock()
            .unwrap()
            .get(&page_idx)
            .is_some_and(|image| image.dimensions() == (texture.width, texture.height));
        if is_current {
            return Some(texture);
        }
    }

    let (width, height, color_image) = {
        let cache = thumbnails.lock().unwrap();
        let image = cache.get(&page_idx)?;
        let rgba = image.to_rgba8();
        (
            image.width(),
            image.height(),
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                rgba.as_raw(),
            ),
        )
    };
    let handle = ctx.load_texture(
        format!("thumb_{page_idx}"),
        color_image,
        egui::TextureOptions::default(),
    );
    let texture = CachedThumbnailTexture {
        width,
        height,
        handle,
    };
    textures
        .lock()
        .unwrap()
        .textures
        .insert(page_idx, texture.clone());
    Some(texture)
}

fn mark_thumbnail_loading(ctx: &egui::Context, page_idx: usize) -> bool {
    let loading_id = egui::Id::new(GRID_LOADING_ID);
    ctx.data_mut(|data| {
        let mut loading = data
            .get_temp::<HashSet<usize>>(loading_id)
            .unwrap_or_default();
        if !loading.insert(page_idx) {
            return false;
        }
        data.insert_temp(loading_id, loading);
        true
    })
}

fn update_grid_zoom(ctx: &egui::Context) -> (f32, bool) {
    let zoom_id = egui::Id::new(GRID_ZOOM_ID);
    let current_zoom = ctx
        .data(|data| data.get_temp::<f32>(zoom_id))
        .unwrap_or(1.0);
    let (zoom_in, zoom_out) = ctx.input(|input| {
        (
            input.key_pressed(egui::Key::Equals) || input.key_pressed(egui::Key::Plus),
            input.key_pressed(egui::Key::Minus),
        )
    });

    let zoom = if zoom_in {
        (current_zoom * GRID_ZOOM_STEP).min(MAX_GRID_ZOOM)
    } else if zoom_out {
        (current_zoom / GRID_ZOOM_STEP).max(MIN_GRID_ZOOM)
    } else {
        current_zoom.clamp(MIN_GRID_ZOOM, MAX_GRID_ZOOM)
    };
    let changed = (zoom - current_zoom).abs() > f32::EPSILON;
    ctx.data_mut(|data| data.insert_temp(zoom_id, zoom));
    (zoom, changed)
}

fn fit_thumbnail_rect(bounds: egui::Rect, width: f32, height: f32, max_size: f32) -> egui::Rect {
    let scale = (max_size / width).min(max_size / height);
    let size = egui::vec2(width * scale, height * scale);
    egui::Rect::from_center_size(bounds.center(), size)
}

fn decode_thumbnail_image(data: &[u8]) -> Option<image::DynamicImage> {
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        use image::AnimationDecoder;
        use image::codecs::gif::GifDecoder;
        use std::io::Cursor;

        let decoder = GifDecoder::new(Cursor::new(data)).ok()?;
        let first_frame = decoder.into_frames().next()?.ok()?;
        Some(image::DynamicImage::from(first_frame.into_buffer()))
    } else {
        image::load_from_memory(data).ok()
    }
}

fn draw_page_number(ui: &egui::Ui, rect: egui::Rect, page_idx: usize) {
    let text = (page_idx + 1).to_string();
    let text_pos = rect.right_bottom() - egui::vec2(6.0, 6.0);
    let galley = ui.painter().layout_no_wrap(
        text.clone(),
        egui::FontId::proportional(14.0),
        egui::Color32::WHITE,
    );
    let background = egui::Rect::from_min_size(
        text_pos - egui::vec2(galley.size().x, galley.size().y),
        galley.size(),
    );
    ui.painter()
        .rect_filled(background, 2.0, egui::Color32::from_black_alpha(160));
    ui.painter().text(
        text_pos,
        egui::Align2::RIGHT_BOTTOM,
        text,
        egui::FontId::proportional(14.0),
        egui::Color32::WHITE,
    );
}
