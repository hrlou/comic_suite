mod image_view;
mod thumbnail_mode;

pub use image_view::ImageViewMode;
pub use thumbnail_mode::ThumbnailMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReaderMode {
    #[default]
    ImageView,
    ThumbnailGrid,
}
