//! Desktop comic reader built around two independent reading modes.
//!
//! [`CBZViewerApp`] owns archive state and coordinates the UI. Image viewing
//! and thumbnail browsing live in separate mode modules; each reports actions
//! for the app to apply. Image decoding/caching is under `cache`, while
//! `comic_archive` supplies archive backends and manifest handling.
//!
//! The `rar`, `7z`, and `webp_animation` Cargo features enable optional
//! formats. The binary entry point is in `main`.

mod app;
mod cache;
mod config;
mod error;
mod macros;
mod modes;
mod prelude;
mod ui;

pub use app::CBZViewerApp;
pub use config::{NAME, WIN_HEIGHT, WIN_WIDTH};
pub use error::AppError;
