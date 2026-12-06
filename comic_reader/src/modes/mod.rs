//! Home, image, thumbnail, and folder presentation modes with shared grid behavior.

pub(crate) mod folder_browser;
pub(crate) mod grid;
pub(crate) mod home_mode;
pub(crate) mod image_view;
pub(crate) mod plugin_search;
pub(crate) mod spread_layout;
pub(crate) mod thumbnail_mode;

pub(crate) use folder_browser::FolderBrowserMode;
pub(crate) use home_mode::HomeMode;
pub(crate) use image_view::ImageViewMode;
pub(crate) use plugin_search::{PluginSearchAction, PluginSearchMode};
pub(crate) use spread_layout::CustomSpreadLayout;
pub(crate) use thumbnail_mode::ThumbnailMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The active reader presentation.
pub(crate) enum ReaderMode {
    /// Welcome screen and recently opened comics, rendered by [`HomeMode`].
    #[default]
    Home,
    /// Single- or double-page reading view.
    ImageView,
    /// Virtualized grid of comic pages.
    ThumbnailGrid,
    /// Browse folders and supported comic archives on disk.
    FolderBrowser,
    /// Edit comic metadata, page notes, and page order.
    ComicEditor,
    /// Application settings and keyboard bindings.
    Settings,
    /// Search an installed content plugin.
    PluginSearch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// An intent emitted by a mode for the app to apply.
pub(crate) enum ModeAction {
    #[default]
    None,
    PreviousPage,
    NextPage,
    ShowThumbnails,
    ShowFolderBrowser,
    ShowImage,
    SelectPage(usize),
}

#[cfg(test)]
mod tests {
    use super::ReaderMode;

    #[test]
    fn application_defaults_to_home() {
        assert_eq!(ReaderMode::default(), ReaderMode::Home);
    }
}
