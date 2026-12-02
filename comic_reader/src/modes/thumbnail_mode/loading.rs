//! Background thumbnail decoding and handoff from loaded-page cache entries.

use super::{
    ThumbnailSource, decode_thumbnail_image,
    texture_cache::{ThumbnailLoadingGuard, mark_thumbnail_loading},
};
use crate::{cache::image_cache::LoadedPage, prelude::*};

pub(super) fn ensure_thumbnail_loaded(
    thumbnail_cache: Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    semaphore: Arc<tokio::sync::Semaphore>,
    page_idx: usize,
    thumbnail_size: u32,
    ctx: egui::Context,
    source: &ThumbnailSource,
) {
    {
        let cache = thumbnail_cache.lock().unwrap();
        if cache
            .get(&page_idx)
            .is_some_and(|thumbnail| thumbnail.width().max(thumbnail.height()) >= thumbnail_size)
        {
            return;
        }
    }

    let filename = source
        .filenames
        .as_ref()
        .and_then(|filenames| filenames.get(page_idx).cloned());
    let Some(filename) = filename else {
        return;
    };
    let remote_page = crate::prelude::is_remote_source(&filename);

    if !remote_page {
        let cached_image = source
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
            let cache = thumbnail_cache.clone();
            let load_ctx = ctx.clone();
            tokio::spawn(async move {
                let _loading_guard = ThumbnailLoadingGuard::new(load_ctx.clone(), page_idx);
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
    }

    if source.loading_pages.lock().unwrap().contains(&page_idx) {
        return;
    }

    let Some(archive) = source.archive.clone() else {
        return;
    };

    if !mark_thumbnail_loading(&ctx, page_idx) {
        return;
    }

    let cache = thumbnail_cache;
    let image_lru = source.image_lru.clone();
    let load_ctx = ctx.clone();
    tokio::spawn(async move {
        let _loading_guard = ThumbnailLoadingGuard::new(load_ctx.clone(), page_idx);
        let Ok(_permit) = semaphore.acquire().await else {
            return;
        };
        let lru_filename = filename.clone();
        let result = tokio::task::spawn_blocking(move || {
            let image_data = {
                let mut guard = archive.lock().unwrap();
                if remote_page {
                    guard.generate_thumbnail_sync(&filename).ok()?
                } else {
                    guard.backend.read_image_by_name_sync(&filename).ok()?
                }
            };
            let image = decode_thumbnail_image(&image_data)?;
            let thumbnail = if remote_page {
                image.resize(
                    thumbnail_size,
                    thumbnail_size,
                    image::imageops::FilterType::Lanczos3,
                )
            } else {
                image.resize(
                    thumbnail_size,
                    thumbnail_size,
                    image::imageops::FilterType::Lanczos3,
                )
            };
            Some(((!remote_page).then_some(image), thumbnail))
        })
        .await;
        let Ok(Some((page_image, thumbnail))) = result else {
            return;
        };

        if let Some(image) = page_image {
            let mut lru = image_lru.lock().unwrap();
            lru.put(
                page_idx,
                LoadedPage {
                    image: PageImage::Static(Arc::new(image)),
                    filename: lru_filename,
                    index: page_idx,
                },
            );
        }

        cache.lock().unwrap().insert(page_idx, thumbnail);
        load_ctx.request_repaint();
    });
}
