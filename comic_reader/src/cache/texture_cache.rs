//! Per-reader-mode egui texture handles, separate from decoded image data.

use crate::prelude::*;

/// Texture cache for the current single page or spread.
pub struct TextureCache {
    pages: Vec<(usize, TextureHandle)>,
    adjustments: crate::config::ImageAdjustments,
}

impl TextureCache {
    pub fn new() -> Self {
        Self {
            pages: Vec::new(),
            adjustments: crate::config::ImageAdjustments::default(),
        }
    }

    pub fn set_adjustments(&mut self, adjustments: crate::config::ImageAdjustments) {
        if self.adjustments != adjustments {
            self.adjustments = adjustments;
            self.clear();
        }
    }

    pub fn adjustments(&self) -> crate::config::ImageAdjustments {
        self.adjustments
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
