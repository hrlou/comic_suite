//! egui texture handles and loading guards used by the virtualized grid.

use crate::prelude::*;

pub(super) const GRID_LOADING_ID: &str = "thumbnail_grid_loading";
const GRID_TEXTURE_CACHE_ID: &str = "thumbnail_grid_textures";

#[derive(Default)]
pub(super) struct GridTextureCache {
    archive_id: usize,
    pub(super) textures: std::collections::HashMap<usize, CachedThumbnailTexture>,
}

#[derive(Clone)]
pub(super) struct CachedThumbnailTexture {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) handle: egui::TextureHandle,
}

pub(super) struct ThumbnailLoadingGuard {
    ctx: egui::Context,
    key: (usize, usize),
}

impl ThumbnailLoadingGuard {
    pub(super) fn new(ctx: egui::Context, key: (usize, usize)) -> Self {
        Self { ctx, key }
    }
}

impl Drop for ThumbnailLoadingGuard {
    fn drop(&mut self) {
        let loading_id = egui::Id::unique(GRID_LOADING_ID);
        self.ctx.data_mut(|data| {
            let mut loading = data
                .get_temp::<HashSet<(usize, usize)>>(loading_id)
                .unwrap_or_default();
            loading.remove(&self.key);
            data.insert_temp(loading_id, loading);
        });
    }
}

pub(super) fn grid_texture_cache(
    ctx: &egui::Context,
    archive_id: usize,
) -> Arc<Mutex<GridTextureCache>> {
    let cache_id = egui::Id::unique(GRID_TEXTURE_CACHE_ID);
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

pub(super) fn clear_grid_texture_cache(ctx: &egui::Context) {
    let cache_id = egui::Id::unique(GRID_TEXTURE_CACHE_ID);
    if let Some(cache) = ctx.data(|data| data.get_temp::<Arc<Mutex<GridTextureCache>>>(cache_id)) {
        cache.lock().unwrap().textures.clear();
    }
}

pub(super) fn get_thumbnail_texture(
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

pub(super) fn mark_thumbnail_loading(ctx: &egui::Context, key: (usize, usize)) -> bool {
    let loading_id = egui::Id::unique(GRID_LOADING_ID);
    ctx.data_mut(|data| {
        let mut loading = data
            .get_temp::<HashSet<(usize, usize)>>(loading_id)
            .unwrap_or_default();
        if !loading.insert(key) {
            return false;
        }

        data.insert_temp(loading_id, loading);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_markers_are_scoped_to_the_thumbnail_cache() {
        let ctx = egui::Context::default();
        assert!(mark_thumbnail_loading(&ctx, (1, 0)));
        assert!(!mark_thumbnail_loading(&ctx, (1, 0)));
        assert!(mark_thumbnail_loading(&ctx, (2, 0)));
        drop(ThumbnailLoadingGuard::new(ctx.clone(), (1, 0)));
        assert!(!mark_thumbnail_loading(&ctx, (2, 0)));
        assert!(mark_thumbnail_loading(&ctx, (1, 0)));
    }
}
