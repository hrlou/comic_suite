//! Decoded-image loading and GPU texture caches.
//!
//! The image cache retains decoded pages across frames; per-view texture
//! caches retain renderer handles and can be invalidated independently.

pub mod image_cache;
pub(crate) mod resume_cache;
pub mod texture_cache;
pub(crate) mod thumbnail_cache;
pub use image_cache::*;
