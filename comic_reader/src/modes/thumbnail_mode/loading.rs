//! Background thumbnail decoding and handoff from loaded-page cache entries.

use super::{
    ThumbnailSource, decode_thumbnail_image,
    texture_cache::{ThumbnailLoadingGuard, mark_thumbnail_loading},
};
use crate::{cache::image_cache::LoadedPage, prelude::*};

pub(super) fn ensure_thumbnail_loaded(
    thumbnail_cache: Arc<Mutex<std::collections::HashMap<usize, image::DynamicImage>>>,
    semaphore: Arc<tokio::sync::Semaphore>,
    failures: Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
    page_idx: usize,
    thumbnail_size: u32,
    ctx: egui::Context,
    source: &ThumbnailSource,
) {
    if failures
        .lock()
        .unwrap()
        .get(&page_idx)
        .is_some_and(|retry_after| Instant::now() < *retry_after)
    {
        return;
    }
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
    let loading_key = (Arc::as_ptr(&thumbnail_cache) as usize, page_idx);

    if !remote_page {
        let cached_image = source
            .image_lru
            .lock()
            .unwrap()
            .get(&page_idx)
            .and_then(|entry| match &entry.image {
                PageImage::Static(image) | PageImage::StaticUnadjusted(image) => {
                    Some(image.clone())
                }
                _ => None,
            });
        if let Some(image) = cached_image {
            if !mark_thumbnail_loading(&ctx, loading_key) {
                return;
            }
            let cache = thumbnail_cache.clone();
            let load_ctx = ctx.clone();
            tokio::spawn(async move {
                let _loading_guard = ThumbnailLoadingGuard::new(load_ctx.clone(), loading_key);
                let Ok(_permit) = semaphore.acquire().await else {
                    log::warn!(
                        "Thumbnail loader stopped while resizing page {}",
                        page_idx + 1
                    );
                    return;
                };
                let result = tokio::task::spawn_blocking(move || {
                    image.resize(
                        thumbnail_size,
                        thumbnail_size,
                        image::imageops::FilterType::Lanczos3,
                    )
                })
                .await;
                let thumbnail = match result {
                    Ok(thumbnail) => thumbnail,
                    Err(error) => {
                        record_failure(&failures, &load_ctx, page_idx, &error.to_string());
                        return;
                    }
                };
                cache.lock().unwrap().insert(page_idx, thumbnail);
                failures.lock().unwrap().remove(&page_idx);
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

    if !mark_thumbnail_loading(&ctx, loading_key) {
        return;
    }

    let cache = thumbnail_cache;
    let image_lru = source.image_lru.clone();
    let load_ctx = ctx.clone();
    tokio::spawn(async move {
        let _loading_guard = ThumbnailLoadingGuard::new(load_ctx.clone(), loading_key);
        let Ok(_permit) = semaphore.acquire().await else {
            log::warn!("Thumbnail loader stopped for page {}", page_idx + 1);
            return;
        };
        let lru_filename = filename.clone();
        let result = tokio::task::spawn_blocking(move || {
            let image_data = {
                let mut guard = archive.lock().unwrap();
                if remote_page {
                    guard.generate_thumbnail_sync(&filename)
                } else {
                    guard.backend.read_image_by_name_sync(&filename)
                }
            }
            .map_err(|error| error.to_string())?;
            let image = decode_thumbnail_image(&image_data)
                .ok_or_else(|| format!("Could not decode thumbnail source {filename}"))?;
            let thumbnail = image.resize(
                thumbnail_size,
                thumbnail_size,
                image::imageops::FilterType::Lanczos3,
            );
            Ok::<_, String>((
                can_cache_full_page(&image_data, remote_page).then_some(image),
                thumbnail,
            ))
        })
        .await;
        let (page_image, thumbnail) = match result {
            Ok(Ok(thumbnails)) => thumbnails,
            Ok(Err(error)) => {
                record_failure(&failures, &load_ctx, page_idx, &error);
                return;
            }
            Err(error) => {
                record_failure(&failures, &load_ctx, page_idx, &error.to_string());
                return;
            }
        };

        if let Some(image) = page_image {
            cache_full_page(&image_lru, page_idx, lru_filename, image);
        }

        cache.lock().unwrap().insert(page_idx, thumbnail);
        failures.lock().unwrap().remove(&page_idx);
        load_ctx.request_repaint();
    });
}

fn can_cache_full_page(data: &[u8], remote_page: bool) -> bool {
    let format = image::guess_format(data);
    !remote_page
        && !matches!(format, Ok(image::ImageFormat::Gif))
        && !(cfg!(feature = "webp_animation") && matches!(format, Ok(image::ImageFormat::WebP)))
}

fn cache_full_page(
    image_lru: &SharedImageCache,
    page_idx: usize,
    filename: String,
    image: DynamicImage,
) {
    let mut lru = image_lru.lock().unwrap();
    if !lru.contains(&page_idx) {
        lru.put(
            page_idx,
            LoadedPage {
                image: PageImage::Static(Arc::new(image)),
                filename,
                index: page_idx,
            },
        );
    }
}

fn record_failure(
    failures: &Mutex<std::collections::HashMap<usize, Instant>>,
    ctx: &egui::Context,
    page_idx: usize,
    error: &str,
) {
    let delay = Duration::from_secs(10);
    log::warn!(
        "Could not load thumbnail for page {}: {error}",
        page_idx + 1
    );
    failures
        .lock()
        .unwrap()
        .insert(page_idx, Instant::now() + delay);
    ctx.request_repaint_after(delay);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_thumbnail_is_backed_off_and_can_retry() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page.png");
        std::fs::write(&path, b"not an image").unwrap();
        let archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let source = ThumbnailSource {
            archive: Some(Arc::new(Mutex::new(archive))),
            filenames: Some(Arc::new(vec!["page.png".to_owned()])),
            image_lru: crate::cache::image_cache::new_image_cache(4),
            loading_pages: Arc::new(Mutex::new(HashSet::new())),
            right_to_left: false,
            dual_page_mode: false,
            spread_mode: SpreadMode::default(),
            aligned_spreads: Default::default(),
            custom_spreads: Default::default(),
        };
        let cache = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let failures = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
        let ctx = egui::Context::default();
        let request = || {
            ensure_thumbnail_loaded(
                cache.clone(),
                semaphore.clone(),
                failures.clone(),
                0,
                64,
                ctx.clone(),
                &source,
            )
        };
        request();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let loading = ctx.data(|data| {
                    data.get_temp::<HashSet<(usize, usize)>>(egui::Id::unique(
                        super::super::texture_cache::GRID_LOADING_ID,
                    ))
                    .is_some_and(|pages| pages.contains(&(Arc::as_ptr(&cache) as usize, 0)))
                });
                if failures.lock().unwrap().contains_key(&0) && !loading {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let retry_after = failures.lock().unwrap()[&0];
        request();
        assert_eq!(failures.lock().unwrap()[&0], retry_after);
        assert!(cache.lock().unwrap().is_empty());

        DynamicImage::new_rgba8(16, 16).save(&path).unwrap();
        failures.lock().unwrap().insert(0, Instant::now());
        request();
        tokio::time::timeout(Duration::from_secs(5), async {
            while cache.lock().unwrap().get(&0).is_none()
                || failures.lock().unwrap().contains_key(&0)
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(!failures.lock().unwrap().contains_key(&0));
    }

    #[test]
    fn thumbnail_loading_does_not_replace_an_existing_page() {
        let cache = crate::cache::image_cache::new_image_cache(2);
        let original = Arc::new(DynamicImage::new_rgba8(2, 2));
        cache.lock().unwrap().put(
            0,
            LoadedPage {
                image: PageImage::Static(original.clone()),
                filename: "original.png".to_owned(),
                index: 0,
            },
        );
        cache_full_page(
            &cache,
            0,
            "other.png".to_owned(),
            DynamicImage::new_rgba8(1, 1),
        );
        let guard = cache.lock().unwrap();
        let page = guard.peek(&0).unwrap();
        assert_eq!(page.filename, "original.png");
        let PageImage::Static(image) = &page.image else {
            panic!("expected static image");
        };
        assert!(Arc::ptr_eq(image, &original));
    }

    #[test]
    fn animated_formats_and_remote_thumbnails_are_not_cached_as_full_pages() {
        assert!(!can_cache_full_page(b"GIF89a", false));
        assert!(!can_cache_full_page(b"\x89PNG\r\n\x1a\n", true));
        assert!(can_cache_full_page(b"\x89PNG\r\n\x1a\n", false));
        let webp = b"RIFF\x00\x00\x00\x00WEBP";
        assert_eq!(
            can_cache_full_page(webp, false),
            !cfg!(feature = "webp_animation")
        );
    }
}
