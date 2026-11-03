//! Errors shared by archive backends and image/manifest operations.

use thiserror::Error;

/// Failure to open, read, parse, or update an archive.
#[derive(Debug, Error)]
pub enum ArchiveError {
    /// The file extension or backend is not supported by this build.
    #[error("Unsupported archive format")]
    UnsupportedArchive,
    /// The archive contains no readable comic pages.
    #[error("No images found in archive")]
    NoImages,
    /// A requested page index is outside the archive's page list.
    #[error("Index out of bounds")]
    IndexOutOfBounds,
    /// Image decoding, resizing, or encoding failed.
    #[error("Image processing error: {0}")]
    ImageProcessingError(String),
    /// Manifest serialization or storage failed.
    #[error("Manifest error: {0}")]
    ManifestError(String),
    /// No manifest file exists in the backend.
    #[error("Manifest not found")]
    ManifestNotFound,
    /// Manifest text could not be parsed.
    #[error("Manifest parse error: {0}")]
    ManifestParseError(String),
    /// A remote page could not be requested or read.
    #[error("Network error: {0}")]
    NetworkError(String),
    /// Filesystem operation failed.
    #[error("IO error: {0}")]
    IoError(String),
    /// ZIP format operation failed.
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// Underlying standard I/O operation failed.
    #[error("Internal IO error: {0}")]
    Io(#[from] std::io::Error),
    /// Backend-specific failure without a more specific variant.
    #[error("Other error: {0}")]
    Other(String),
}
