//! Decoded page representations, the LRU image cache, and asynchronous loading.

use crate::prelude::*;
use std::io::Cursor;

#[cfg(feature = "webp_animation")]
use webp_animation::Decoder as WebpAnimDecoder;

/// Represents a decoded page image (static or animated).
#[derive(Clone)]
pub enum PageImage {
    /// A single decoded image.
    Static(Arc<DynamicImage>),
    /// A GIF or a static preview of an animated image, without adjustments.
    StaticUnadjusted(Arc<DynamicImage>),
    /// Frames and delays for an animated GIF.
    AnimatedGif {
        frames: Vec<egui::TextureHandle>,
        delays: Vec<u16>,
        start_time: Instant,
    },
    /// Frames and delays for an animated WebP (enabled by `webp_animation`).
    #[cfg(feature = "webp_animation")]
    AnimatedWebP {
        frames: Vec<egui::TextureHandle>,
        delays: Vec<u16>,
        start_time: Instant,
    },
}

impl PageImage {
    /// Returns the dimensions of the image.
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            PageImage::Static(img) | PageImage::StaticUnadjusted(img) => img.dimensions(),
            PageImage::AnimatedGif { frames, .. } => {
                if let Some(frame) = frames.first() {
                    (frame.resolution()[0] as u32, frame.resolution()[1] as u32)
                } else {
                    (0, 0)
                }
            }
            #[cfg(feature = "webp_animation")]
            PageImage::AnimatedWebP { frames, .. } => {
                if let Some(frame) = frames.first() {
                    (frame.resolution()[0] as u32, frame.resolution()[1] as u32)
                } else {
                    (0, 0)
                }
            }
        }
    }
}

/// A loaded page, ready for display.
#[derive(Clone)]
pub struct LoadedPage {
    /// Decoded source image or animation.
    pub image: PageImage,
    /// Zero-based position in the archive's page list.
    pub index: usize,
    /// Archive-relative path used to load this page.
    pub filename: String,
}

/// Shared LRU cache for images.
pub type SharedImageCache = Arc<Mutex<LruCache<usize, LoadedPage>>>;

/// Create a new shared LRU cache for images.
pub fn new_image_cache(size: usize) -> SharedImageCache {
    Arc::new(Mutex::new(LruCache::new(NonZeroUsize::new(size).unwrap())))
}

// Macro to extract frames and delays and upload as egui textures
macro_rules! extract_animation_frames {
    ($frames:expr, $delays:expr, $ctx:expr) => {{
        let mut textures = Vec::with_capacity($frames.len());
        for (i, color_image) in $frames.into_iter().enumerate() {
            let handle = $ctx.load_texture(
                format!("anim_frame_{}", i),
                color_image,
                egui::TextureOptions::default(),
            );
            textures.push(handle);
        }
        (textures, $delays)
    }};
}

#[cfg(feature = "webp_animation")]
fn try_decode_animated_webp(
    buf: &[u8],
    ctx: &egui::Context,
) -> Option<(Vec<egui::TextureHandle>, Vec<u16>)> {
    let decoder = WebpAnimDecoder::new(buf).ok()?;
    let mut frames = Vec::new();
    let mut delays = Vec::new();
    let mut prev_timestamp = 0u32;

    for frame in decoder {
        let timestamp = frame.timestamp();
        let mut delay = timestamp.saturating_sub(prev_timestamp as i32) as u16;
        if delay < 20 {
            delay = 20;
        } // Clamp to at least 20ms (50 FPS max)
        delays.push(delay);
        prev_timestamp = timestamp as u32;

        let (width, height) = frame.dimensions();
        let img = image::RgbaImage::from_raw(width, height, frame.data().to_vec())?;
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        frames.push(color_image);
    }
    if frames.len() > 1 {
        let (textures, delays) = extract_animation_frames!(frames, delays, ctx);
        Some((textures, delays))
    } else {
        None
    }
}
fn decode_gif(buf: &[u8], ctx: &egui::Context) -> Option<(Vec<egui::TextureHandle>, Vec<u16>)> {
    let cursor = Cursor::new(buf);
    let decoder = GifDecoder::new(cursor).ok()?;
    let frames = decoder.into_frames().collect::<Result<Vec<_>, _>>().ok()?;

    let mut color_frames = Vec::with_capacity(frames.len());
    let mut delays = Vec::with_capacity(frames.len());

    for frame in frames {
        let delay = frame.delay().numer_denom_ms().0; // delay numerator (ms)
        delays.push(delay as u16);
        let buffer = frame.buffer();
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [buffer.width() as usize, buffer.height() as usize],
            buffer.as_raw(),
        );
        color_frames.push(color_image);
    }
    if color_frames.len() > 1 {
        let (textures, delays) = extract_animation_frames!(color_frames, delays, ctx);
        Some((textures, delays))
    } else {
        None
    }
}

fn decode_page_image(
    buf: &[u8],
    filename: &str,
    ctx: &egui::Context,
) -> Result<PageImage, image::ImageError> {
    match image::guess_format(buf) {
        Ok(image::ImageFormat::Gif) => {
            if let Some((frames, delays)) = decode_gif(buf, ctx) {
                return Ok(PageImage::AnimatedGif {
                    frames,
                    delays,
                    start_time: Instant::now(),
                });
            }
        }
        #[cfg(feature = "webp_animation")]
        Ok(image::ImageFormat::WebP) => {
            if let Some((frames, delays)) = try_decode_animated_webp(buf, ctx) {
                return Ok(PageImage::AnimatedWebP {
                    frames,
                    delays,
                    start_time: Instant::now(),
                });
            }
        }
        _ => {}
    }

    if filename.to_lowercase().ends_with(".gif") {
        if let Some((frames, delays)) = decode_gif(buf, ctx) {
            return Ok(PageImage::AnimatedGif {
                frames,
                delays,
                start_time: Instant::now(),
            });
        }
    }

    #[cfg(feature = "webp_animation")]
    if filename.to_lowercase().ends_with(".webp") {
        if let Some((frames, delays)) = try_decode_animated_webp(buf, ctx) {
            return Ok(PageImage::AnimatedWebP {
                frames,
                delays,
                start_time: Instant::now(),
            });
        }
    }

    let exclude_adjustments = crate::image_adjustments::excludes_adjustments(buf)?;
    image::load_from_memory(buf).map(|image| {
        if exclude_adjustments {
            PageImage::StaticUnadjusted(Arc::new(image))
        } else {
            PageImage::Static(Arc::new(image))
        }
    })
}

struct LoadingPageGuard {
    page: usize,
    loading_pages: Arc<Mutex<std::collections::HashSet<usize>>>,
    ctx: egui::Context,
}

impl Drop for LoadingPageGuard {
    fn drop(&mut self) {
        if let Ok(mut loading_pages) = self.loading_pages.lock() {
            loading_pages.remove(&self.page);
        }
        self.ctx.request_repaint();
    }
}

fn mark_failed_page(
    failed_pages: &Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
    page: usize,
) {
    if let Ok(mut failed_pages) = failed_pages.lock() {
        failed_pages.insert(page, Instant::now() + Duration::from_secs(10));
    }
}

/// Asynchronously load an image from the archive and insert into the cache.
pub async fn load_image_async(
    page: usize,
    filenames: Arc<Vec<String>>,
    archive: Arc<Mutex<ImageArchive>>,
    image_lru: SharedImageCache,
    loading_pages: Arc<Mutex<std::collections::HashSet<usize>>>,
    failed_pages: Arc<Mutex<std::collections::HashMap<usize, Instant>>>,
    ctx: egui::Context,
) -> Result<(), AppError> {
    if failed_pages
        .lock()
        .ok()
        .and_then(|failed_pages| failed_pages.get(&page).copied())
        .is_some_and(|retry_after| Instant::now() < retry_after)
    {
        return Ok(());
    }

    {
        let Ok(mut loading) = loading_pages.lock() else {
            return Err(AppError::PoisonedResource("image loading state".to_string()));
        };
        if loading.contains(&page) {
            return Ok(());
        }
        loading.insert(page);
    }
    let _loading_guard = LoadingPageGuard {
        page,
        loading_pages: Arc::clone(&loading_pages),
        ctx: ctx.clone(),
    };

    let image_cached = match image_lru.lock() {
        Ok(mut image_lru) => image_lru.get(&page).is_some(),
        Err(_) => return Err(AppError::PoisonedResource("image cache".to_string())),
    };
    if image_cached {
        return Ok(());
    }

    let filename = filenames
        .get(page)
        .cloned()
        .ok_or(AppError::IndexOutOfBounds)?;

    // Archive backends provide a synchronous read for use on this blocking worker.
    let archive_clone = archive.clone();
    let read_filename = filename.clone();
    let buf: Vec<u8> = match tokio::task::spawn_blocking(move || {
        let mut archive = archive_clone
            .lock()
            .map_err(|_| {
                comic_archive::error::ArchiveError::PoisonedResource("comic archive".to_string())
            })?;
        archive.backend.read_image_by_name_sync(&read_filename)
    })
    .await
    {
        Ok(Ok(data)) => data,
        Ok(Err(e)) => {
            warn!("Failed to read page {} ({filename}): {e}", page + 1);
            mark_failed_page(&failed_pages, page);
            return Err(e.into());
        }
        Err(e) => {
            warn!(
                "Failed to start image read for page {} ({filename}): {e}",
                page + 1
            );
            mark_failed_page(&failed_pages, page);
            return Err(AppError::TaskFailed(e.to_string()));
        }
    };

    let filename_clone = filename.clone();
    let ctx_clone = ctx.clone();
    let image_lru_clone = image_lru.clone();

    let decoded = tokio::task::spawn_blocking(move || {
        let image = decode_page_image(&buf, &filename_clone, &ctx_clone)?;
        let loaded_page = LoadedPage {
            image,
            index: page,
            filename: filename_clone,
        };
        image_lru_clone.lock().unwrap().put(page, loaded_page);
        Ok::<(), image::ImageError>(())
    })
    .await;

    match decoded {
        Ok(Ok(())) => debug!("Loaded image page {} into LRU cache", page),
        Ok(Err(error)) => {
            warn!("Failed to decode page {} ({filename}): {error}", page + 1);
            mark_failed_page(&failed_pages, page);
            return Err(error.into());
        }
        Err(error) => {
            warn!(
                "Image decoding task failed for page {} ({filename}): {error}",
                page + 1
            );
            mark_failed_page(&failed_pages, page);
            return Err(AppError::TaskFailed(error.to_string()));
        }
    }
    if let Ok(mut failed_pages) = failed_pages.lock() {
        failed_pages.remove(&page);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_frame_gif_is_recognized_from_content() {
        let image = DynamicImage::new_rgba8(2, 2);
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Gif).unwrap();
        let page = decode_page_image(bytes.get_ref(), "page.png", &egui::Context::default())
            .expect("decode GIF");
        assert!(matches!(page, PageImage::StaticUnadjusted(_)));
    }

    #[test]
    fn animated_png_preview_is_not_adjusted() {
        let image = DynamicImage::new_rgba8(2, 2);
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let mut png = bytes.into_inner();
        // Insert an APNG animation-control chunk immediately after IHDR.
        let animation_control = [
            0, 0, 0, 8, 97, 99, 84, 76, 0, 0, 0, 2, 0, 0, 0, 0, 243, 141, 147, 112,
        ];
        png.splice(33..33, animation_control);
        let page = decode_page_image(&png, "page.png", &egui::Context::default())
            .expect("decode APNG preview");
        assert!(matches!(page, PageImage::StaticUnadjusted(_)));
    }

    #[cfg(feature = "webp_animation")]
    #[test]
    fn animated_webp_decodes_as_animation() {
        let mut encoder = webp_animation::Encoder::new((2, 2)).unwrap();
        encoder.add_frame(&[10, 20, 30, 255].repeat(4), 0).unwrap();
        encoder
            .add_frame(&[40, 50, 60, 255].repeat(4), 100)
            .unwrap();
        let bytes = encoder.finalize(200).unwrap();
        let page = decode_page_image(&bytes, "page.webp", &egui::Context::default()).unwrap();
        assert!(matches!(page, PageImage::AnimatedWebP { .. }));
    }

    #[test]
    fn cloned_static_pages_share_decoded_image_memory() {
        let page = LoadedPage {
            image: PageImage::Static(Arc::new(DynamicImage::new_rgba8(8, 8))),
            index: 0,
            filename: "page.png".to_owned(),
        };
        let cloned = page.clone();
        let (PageImage::Static(original), PageImage::Static(copy)) = (&page.image, &cloned.image)
        else {
            panic!("expected static pages");
        };
        assert!(Arc::ptr_eq(original, copy));
    }
}
