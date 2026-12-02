//! Shared egui components used by the reader modes and app shell.
//!
//! Image rendering and input helpers are in `image`; toolbar, diagnostics,
//! display settings, and manifest editing are separate UI components.

pub mod diagnostics;
pub mod display;
mod fonts;
pub mod image;
pub mod log;
pub mod toolbar;

pub use image::*;
pub mod manifest_editor;
pub(crate) use fonts::{setup_fonts, system_font_families};
