//! Reader modes and their handoff to application orchestration.
//!
//! Each mode owns its presentation state and returns a [`ModeAction`] rather
//! than directly changing archive or application state.

mod image_view;
pub(crate) mod thumbnail_mode;

pub(crate) use image_view::ImageViewMode;
pub(crate) use thumbnail_mode::ThumbnailMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The active reader presentation.
pub(crate) enum ReaderMode {
    #[default]
    ImageView,
    ThumbnailGrid,
}

impl ReaderMode {
    pub(crate) fn toggle_thumbnail_grid(self) -> Self {
        match self {
            Self::ImageView => Self::ThumbnailGrid,
            Self::ThumbnailGrid => Self::ImageView,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// An intent emitted by a mode for the app to apply.
pub(crate) enum ModeAction {
    #[default]
    None,
    PreviousPage,
    NextPage,
    ShowThumbnails,
    ShowImage,
    SelectPage(usize),
}

#[cfg(test)]
mod tests {
    use super::ReaderMode;

    #[test]
    fn thumbnail_mode_toggle_switches_between_reader_modes() {
        assert_eq!(
            ReaderMode::ImageView.toggle_thumbnail_grid(),
            ReaderMode::ThumbnailGrid
        );
        assert_eq!(
            ReaderMode::ThumbnailGrid.toggle_thumbnail_grid(),
            ReaderMode::ImageView
        );
    }
}
