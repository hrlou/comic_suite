//! Shared egui components used by the reader modes and app shell.
//!
//! Image rendering and input helpers are in `image`; toolbar, diagnostics,
//! display settings, and manifest editing are separate UI components.

pub mod debug_menu;
pub mod display;
pub mod image;
pub mod log;
pub mod toolbar;

pub use image::*;
pub mod manifest_editor;

use crate::prelude::*;

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "fa-solid".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fa-solid-900.ttf"
        ))),
    );

    fonts.families.insert(
        FontFamily::Name("FontAwesome".into()),
        vec!["fa-solid".to_owned()],
    );

    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(1, "fa-solid".to_owned());
    ctx.set_fonts(fonts);
}
