//! Desktop comic reader with separate image, thumbnail, and folder modes.
//!
//! [`CBZViewerApp`] owns archive state and coordinates the UI. Presentation
//! modes and shared grid behavior live under `modes`; image decoding/caching
//! is under `cache`, while `comic_archive` supplies archive backends.
//!
//! The `rar`, `7z`, and `webp_animation` Cargo features enable optional
//! formats. The binary entry point is in `main`.

mod app;
mod cache;
mod config;
mod controls;
mod error;
mod image_adjustments;
mod macros;
mod modes;
pub mod plugins;
mod prelude;
mod ui;

pub use app::CBZViewerApp;
pub use config::{NAME, WIN_HEIGHT, WIN_WIDTH};
pub use error::AppError;
pub use ui::log::initialize_logging;
