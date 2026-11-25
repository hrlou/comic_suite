//! Common archive types for downstream crates.

#[cfg(feature = "rar")]
pub use crate::RarImageArchive;
#[cfg(feature = "7z")]
pub use crate::SevenZipImageArchive;
pub use crate::error::ArchiveError;
pub use crate::model::{
    ExternalPages, Manifest, Metadata, PageMetadata, ReadingSettings, SpreadAlignment, SpreadMode,
};
pub use crate::{
    ImageArchive, ImageArchiveTrait, WebCacheMonitor, WebCacheStats, WebImageArchive,
    ZipImageArchive,
};
