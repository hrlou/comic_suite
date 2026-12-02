//! Per-reader-mode egui texture handles, separate from decoded image data.

use crate::prelude::*;

/// Texture cache for the current single page or spread.
pub struct TextureCache {
    pages: Vec<(usize, TextureHandle)>,
}

impl TextureCache {
    pub fn new() -> Self {
        Self { pages: Vec::new() }
    }

    pub fn get_single(&self, page_idx: usize) -> Option<&TextureHandle> {
        self.pages
            .iter()
            .find(|(index, _)| *index == page_idx)
            .map(|(_, handle)| handle)
    }

    pub fn set_single(&mut self, page_idx: usize, handle: TextureHandle) {
        if let Some((_, existing)) = self.pages.iter_mut().find(|(index, _)| *index == page_idx) {
            *existing = handle;
        } else {
            if self.pages.len() == 2 {
                drop(self.pages.remove(0));
            }
            self.pages.push((page_idx, handle));
        }
    }

    pub fn clear(&mut self) {
        self.pages.clear();
    }
}
