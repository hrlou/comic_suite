//! Archive backends and manifest handling shared by the reader and utilities.
//!
//! [`ImageArchive`] normalizes directory and archive access behind
//! [`ImageArchiveTrait`]. ZIP/CBZ and folder support are built in; RAR and 7z
//! require their matching Cargo features. Web archives use a manifest's
//! per-page URL sources and can be wrapped with [`WebImageArchive`] for
//! caching and network statistics.
//!
//! Enable the `async` feature for asynchronous backend operations. Without it,
//! the same archive API is synchronous.

pub mod error;
pub mod model;
pub mod prelude;

mod zip_archive;
pub use zip_archive::ZipImageArchive;

mod web_archive;
pub use web_archive::WebImageArchive;

#[cfg(feature = "async")]
pub mod editor;
#[cfg(feature = "async")]
pub use editor::{
    ComicEditor, convert_to_cbz, convert_to_cbz_with_progress, create_cbz, default_cbz_output_path,
};

mod folder_archive;
pub use folder_archive::FolderImageArchive;

#[cfg(feature = "rar")]
mod rar_archive;
#[cfg(feature = "rar")]
pub use rar_archive::RarImageArchive;

#[cfg(feature = "7z")]
mod seven_zip_archive;
#[cfg(feature = "7z")]
pub use seven_zip_archive::SevenZipImageArchive;

use image::codecs::jpeg::JpegEncoder;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use crate::prelude::*;

/// Decode an image for thumbnail generation with optional decoder limits.
pub fn decode_thumbnail_image(
    image_data: &[u8],
    limits: Option<image::Limits>,
) -> Result<image::DynamicImage, ArchiveError> {
    let mut reader = image::ImageReader::new(Cursor::new(image_data))
        .with_guessed_format()
        .map_err(|error| {
            ArchiveError::ImageProcessingError(format!("Failed to load image: {error}"))
        })?;
    if let Some(limits) = limits {
        reader.limits(limits);
    }
    reader.decode().map_err(|error| {
        ArchiveError::ImageProcessingError(format!("Failed to load image: {error}"))
    })
}

#[macro_export]
/// Test a filename suffix against the image formats accepted by the backends.
macro_rules! is_supported_format {
    ($name:expr) => {
        $name.ends_with(".jpg")
            || $name.ends_with(".jpeg")
            || $name.ends_with(".png")
            || $name.ends_with(".gif")
            || $name.ends_with(".bmp")
            || $name.ends_with(".webp")
    };
}

/// Construct a backend, migrate legacy URL manifests, and wrap URL-backed pages.
///
/// The macro expects an archive type implementing [`ImageArchiveTrait`], a
/// filesystem path expression, and optionally whether remote pages are cached
/// to temporary files.
#[macro_export]
macro_rules! archive_case {
    ($archive_ty:ty, $path:expr) => {
        $crate::archive_case!($archive_ty, $path, true)
    };
    (
        $archive_ty:ty, $path:expr, $use_temp_files:expr
    ) => {{
        async {
            let archive = <$archive_ty>::new($path)?;
            let mut manifest = match archive.read_manifest_string().await {
                Ok(manifest_str) => {
                    match $crate::model::Manifest::upgrade_to_current(&manifest_str) {
                        Ok(upgraded) => upgraded,
                        Err(_) => {
                            toml::from_str(&manifest_str).unwrap_or_else(|_| Manifest::default())
                        }
                    }
                }
                Err(_) => Manifest::default(),
            };
            manifest.migrate_legacy_external_pages();
            manifest.migrate_legacy_stitches(&archive.list_images());

            let use_temp_files = $use_temp_files && manifest.has_remote_pages();
            let backend: Box<dyn ImageArchiveTrait> = Box::new(
                WebImageArchive::new_with_temp_files(archive, manifest.clone(), use_temp_files)?,
            );

            Ok(ImageArchive {
                path: $path.to_path_buf(),
                manifest,
                backend,
            })
        }
    }};
}

// =======================
// Trait and API (async)
// =======================
#[cfg(feature = "async")]
#[async_trait::async_trait]
/// Operations required of a comic archive backend.
///
/// The `async` feature makes image and manifest reads asynchronous; listing
/// images and the explicitly synchronous read hook remain synchronous.
pub trait ImageArchiveTrait: Send + Sync {
    /// Return supported image paths in reading order.
    fn list_images(&self) -> Vec<String>;
    /// Whether this backend can add and remove non-page assets.
    fn supports_archive_assets(&self) -> bool {
        false
    }
    /// Bytes downloaded over the network so far, or zero for local backends.
    fn network_bytes_downloaded(&self) -> u64 {
        0
    }
    /// Current web-cache counters when this backend tracks them.
    fn web_cache_stats(&self) -> Result<Option<WebCacheStats>, ArchiveError> {
        Ok(None)
    }
    /// A live monitor for cache counters, when available.
    fn web_cache_monitor(&self) -> Option<WebCacheMonitor> {
        None
    }
    /// Read a non-page asset stored inside the comic, if it exists.
    fn read_archive_asset_sync(&self, _filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        Ok(None)
    }
    /// Add or replace a non-page asset synchronously.
    fn write_archive_asset_sync(
        &mut self,
        _filename: &str,
        _bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        Err(ArchiveError::Other(
            "This archive backend does not support storing assets".to_string(),
        ))
    }
    /// Remove a non-page asset synchronously.
    fn remove_archive_asset_sync(&mut self, _filename: &str) -> Result<(), ArchiveError> {
        Err(ArchiveError::Other(
            "This archive backend does not support removing assets".to_string(),
        ))
    }
    /// Add or replace a non-page asset.
    async fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.write_archive_asset_sync(filename, bytes)
    }
    /// Remove a non-page asset.
    async fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.remove_archive_asset_sync(filename)
    }
    /// Invalidate a backend's in-memory copy of a remote source.
    fn clear_cached_image(&mut self, _source: &str) -> Result<(), ArchiveError> {
        Ok(())
    }
    /// Read one image using a blocking backend operation.
    fn read_image_by_name_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError>;
    /// Read an image by its path as returned by [`Self::list_images`].
    async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError>;
    /// Read the manifest's TOML source.
    async fn read_manifest_string(&self) -> Result<String, ArchiveError>;
    /// Parse and return the manifest.
    async fn read_manifest(&self) -> Result<Manifest, ArchiveError>;
    /// Serialize and store the manifest.
    async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError>;
}

#[cfg(not(feature = "async"))]
/// Operations required of a comic archive backend.
///
/// The `async` feature switches image and manifest reads to asynchronous
/// methods; the synchronous build exposes the same operations directly.
pub trait ImageArchiveTrait: Send + Sync {
    /// Return supported image paths in reading order.
    fn list_images(&self) -> Vec<String>;
    /// Whether this backend can add and remove non-page assets.
    fn supports_archive_assets(&self) -> bool {
        false
    }
    /// Bytes downloaded over the network so far, or zero for local backends.
    fn network_bytes_downloaded(&self) -> u64 {
        0
    }
    /// Current web-cache counters when this backend tracks them.
    fn web_cache_stats(&self) -> Result<Option<WebCacheStats>, ArchiveError> {
        Ok(None)
    }
    /// A live monitor for cache counters, when available.
    fn web_cache_monitor(&self) -> Option<WebCacheMonitor> {
        None
    }
    /// Read a non-page asset stored inside the comic, if it exists.
    fn read_archive_asset_sync(&self, _filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        Ok(None)
    }
    /// Add or replace a non-page asset synchronously.
    fn write_archive_asset_sync(
        &mut self,
        _filename: &str,
        _bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        Err(ArchiveError::Other(
            "This archive backend does not support storing assets".to_string(),
        ))
    }
    /// Remove a non-page asset synchronously.
    fn remove_archive_asset_sync(&mut self, _filename: &str) -> Result<(), ArchiveError> {
        Err(ArchiveError::Other(
            "This archive backend does not support removing assets".to_string(),
        ))
    }
    /// Invalidate a backend's in-memory copy of a remote source.
    fn clear_cached_image(&mut self, _source: &str) -> Result<(), ArchiveError> {
        Ok(())
    }
    /// Read an image by its path as returned by [`Self::list_images`].
    fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError>;
    /// Read the manifest's TOML source.
    fn read_manifest_string(&self) -> Result<String, ArchiveError>;
    /// Parse and return the manifest.
    fn read_manifest(&self) -> Result<Manifest, ArchiveError>;
    /// Serialize and store the manifest.
    fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError>;
}

/// Snapshot of bytes, requests, and images currently held by a web cache.
#[derive(Debug, Clone)]
pub struct WebCacheStats {
    /// Total bytes fetched from remote image URLs.
    pub network_bytes_downloaded: u64,
    /// Remote image requests currently in progress.
    pub active_requests: u64,
    /// Number of images retained in the cache.
    pub cached_images: usize,
    /// Approximate total size of cached image bytes.
    pub cached_bytes: u64,
    /// Temporary directory used for file-backed cache entries, if enabled.
    pub cache_directory: Option<PathBuf>,
}

/// Shared counters that can be sampled while a web archive is being read.
#[derive(Clone)]
pub struct WebCacheMonitor {
    pub(crate) network_bytes_downloaded: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) active_requests: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) cached_images: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) cached_bytes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) cache_directory: Option<PathBuf>,
    pub(crate) entries: std::sync::Weak<
        std::sync::Mutex<std::collections::HashMap<String, web_archive::CachedImage>>,
    >,
}

impl WebCacheMonitor {
    /// Read the current counters into a detached snapshot.
    pub fn snapshot(&self) -> WebCacheStats {
        use std::sync::atomic::Ordering;

        WebCacheStats {
            network_bytes_downloaded: self.network_bytes_downloaded.load(Ordering::Relaxed),
            active_requests: self.active_requests.load(Ordering::Relaxed),
            cached_images: self.cached_images.load(Ordering::Relaxed) as usize,
            cached_bytes: self.cached_bytes.load(Ordering::Relaxed),
            cache_directory: self.cache_directory.clone(),
        }
    }
}

/// Open archive, its parsed manifest, and the backend that serves its pages.
pub struct ImageArchive {
    /// Original path passed to [`ImageArchive::process`].
    pub path: PathBuf,
    /// Parsed comic metadata and optional external page list.
    pub manifest: Manifest,
    /// Concrete archive implementation behind the common interface.
    pub backend: Box<dyn ImageArchiveTrait>,
}

impl ImageArchive {
    /// Open a directory or supported archive and load its manifest.
    #[cfg(feature = "async")]
    pub async fn process(path: &Path) -> Result<Self, ArchiveError> {
        Self::process_with_web_cache(path, true).await
    }

    #[cfg(feature = "async")]
    /// Open an archive, optionally keeping downloaded web images in temp files.
    pub async fn process_with_web_cache(
        path: &Path,
        use_temp_files: bool,
    ) -> Result<Self, ArchiveError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if path.is_dir() {
            archive_case!(FolderImageArchive, path, use_temp_files).await
        } else {
            match ext.as_str() {
                "cbz" | "zip" => archive_case!(ZipImageArchive, path, use_temp_files).await,
                #[cfg(feature = "rar")]
                "cbr" | "rar" => archive_case!(RarImageArchive, path, use_temp_files).await,
                #[cfg(feature = "7z")]
                "cb7" | "7z" => archive_case!(SevenZipImageArchive, path, use_temp_files).await,
                _ => Err(ArchiveError::UnsupportedArchive),
            }
        }
    }

    #[cfg(not(feature = "async"))]
    /// Open a directory or supported archive using the synchronous API.
    pub fn process(path: &Path) -> Result<Self, ArchiveError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if path.is_dir() {
            FolderImageArchive::new(path).and_then(|archive| {
                let mut manifest = match archive.read_manifest_string() {
                    Ok(manifest_str) => {
                        match crate::model::Manifest::upgrade_to_current(&manifest_str) {
                            Ok(upgraded) => upgraded,
                            Err(_) => toml::from_str(&manifest_str)
                                .unwrap_or_else(|_| Manifest::default()),
                        }
                    }
                    Err(_) => Manifest::default(),
                };
                manifest.migrate_legacy_external_pages();
                manifest.migrate_legacy_stitches(&archive.list_images());
                let backend: Box<dyn ImageArchiveTrait> = Box::new(
                    WebImageArchive::new_with_temp_files(archive, manifest.clone(), false)?,
                );
                Ok(ImageArchive {
                    path: path.to_path_buf(),
                    manifest,
                    backend,
                })
            })
        } else {
            match ext.as_str() {
                "cbz" | "zip" => ZipImageArchive::new(path).and_then(|archive| {
                    let mut manifest = match archive.read_manifest_string() {
                        Ok(manifest_str) => {
                            match crate::model::Manifest::upgrade_to_current(&manifest_str) {
                                Ok(upgraded) => upgraded,
                                Err(_) => toml::from_str(&manifest_str)
                                    .unwrap_or_else(|_| Manifest::default()),
                            }
                        }
                        Err(_) => Manifest::default(),
                    };
                    manifest.migrate_legacy_external_pages();
                    manifest.migrate_legacy_stitches(&archive.list_images());
                    let backend: Box<dyn ImageArchiveTrait> = Box::new(
                        WebImageArchive::new_with_temp_files(archive, manifest.clone(), false)?,
                    );
                    Ok(ImageArchive {
                        path: path.to_path_buf(),
                        manifest,
                        backend,
                    })
                }),
                #[cfg(feature = "rar")]
                "cbr" | "rar" => RarImageArchive::new(path).and_then(|archive| {
                    let mut manifest = match archive.read_manifest_string() {
                        Ok(manifest_str) => {
                            match crate::model::Manifest::upgrade_to_current(&manifest_str) {
                                Ok(upgraded) => upgraded,
                                Err(_) => toml::from_str(&manifest_str)
                                    .unwrap_or_else(|_| Manifest::default()),
                            }
                        }
                        Err(_) => Manifest::default(),
                    };
                    manifest.migrate_legacy_external_pages();
                    manifest.migrate_legacy_stitches(&archive.list_images());
                    let backend: Box<dyn ImageArchiveTrait> = Box::new(
                        WebImageArchive::new_with_temp_files(archive, manifest.clone(), false)?,
                    );
                    Ok(ImageArchive {
                        path: path.to_path_buf(),
                        manifest,
                        backend,
                    })
                }),
                #[cfg(feature = "7z")]
                "cb7" | "7z" => SevenZipImageArchive::new(path).and_then(|archive| {
                    let mut manifest = match archive.read_manifest_string() {
                        Ok(manifest_str) => {
                            match crate::model::Manifest::upgrade_to_current(&manifest_str) {
                                Ok(upgraded) => upgraded,
                                Err(_) => toml::from_str(&manifest_str)
                                    .unwrap_or_else(|_| Manifest::default()),
                            }
                        }
                        Err(_) => Manifest::default(),
                    };
                    manifest.migrate_legacy_external_pages();
                    manifest.migrate_legacy_stitches(&archive.list_images());
                    let backend: Box<dyn ImageArchiveTrait> = Box::new(
                        WebImageArchive::new_with_temp_files(archive, manifest.clone(), false)?,
                    );
                    Ok(ImageArchive {
                        path: path.to_path_buf(),
                        manifest,
                        backend,
                    })
                }),
                _ => Err(ArchiveError::UnsupportedArchive),
            }
        }
    }

    /// Generate a JPEG thumbnail for the given image in the archive.
    #[cfg(feature = "async")]
    /// Generate a 200-by-200-bounded JPEG preview at quality 80.
    pub async fn generate_thumbnail(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        if crate::model::is_remote_source(filename) {
            let cache_path = crate::model::remote_page_thumbnail_path(filename);
            if let Some(bytes) = self.backend.read_archive_asset_sync(&cache_path)?
                && image::load_from_memory(&bytes).is_ok()
            {
                return Ok(bytes);
            }
        }

        let image_data = self.read_image_by_name(filename).await?;
        let thumbnail = Self::encode_thumbnail(&image_data)?;
        if crate::model::is_remote_source(filename) && self.supports_archive_assets() {
            self.backend
                .write_archive_asset(
                    &crate::model::remote_page_thumbnail_path(filename),
                    &thumbnail,
                )
                .await?;
        }

        Ok(thumbnail)
    }

    /// Generate a 200-by-200-bounded JPEG preview at quality 80.
    pub fn generate_thumbnail_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        if crate::model::is_remote_source(filename) {
            let cache_path = crate::model::remote_page_thumbnail_path(filename);
            if let Some(bytes) = self.backend.read_archive_asset_sync(&cache_path)?
                && image::load_from_memory(&bytes).is_ok()
            {
                return Ok(bytes);
            }
        }

        #[cfg(feature = "async")]
        let image_data = self.backend.read_image_by_name_sync(filename)?;
        #[cfg(not(feature = "async"))]
        let image_data = self.backend.read_image_by_name(filename)?;
        let thumbnail = Self::encode_thumbnail(&image_data)?;
        if crate::model::is_remote_source(filename) && self.supports_archive_assets() {
            self.backend.write_archive_asset_sync(
                &crate::model::remote_page_thumbnail_path(filename),
                &thumbnail,
            )?;
        }

        Ok(thumbnail)
    }

    #[cfg(not(feature = "async"))]
    /// Generate a 200-by-200-bounded JPEG preview at quality 80.
    pub fn generate_thumbnail(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        self.generate_thumbnail_sync(filename)
    }

    /// List image paths in archive reading order.
    pub fn list_images(&self) -> Vec<String> {
        self.manifest.order_filenames(self.backend.list_images())
    }

    /// Whether this archive can persist additional assets such as page images.
    pub fn supports_archive_assets(&self) -> bool {
        self.backend.supports_archive_assets()
    }

    /// Read a non-page asset stored inside the comic, if it exists.
    pub fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        self.backend.read_archive_asset_sync(filename)
    }

    /// Add or replace an archive asset.
    #[cfg(feature = "async")]
    pub async fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.backend.write_archive_asset(filename, bytes).await
    }

    /// Add or replace an archive asset.
    #[cfg(not(feature = "async"))]
    pub fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.backend.write_archive_asset_sync(filename, bytes)
    }

    /// Remove an archive asset.
    #[cfg(feature = "async")]
    pub async fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.backend.remove_archive_asset(filename).await
    }

    /// Remove an archive asset.
    #[cfg(not(feature = "async"))]
    pub fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.backend.remove_archive_asset_sync(filename)
    }

    /// Clear a remote source's response cache, if the backend has one.
    pub fn clear_cached_image(&mut self, source: &str) -> Result<(), ArchiveError> {
        self.backend.clear_cached_image(source)
    }

    #[cfg(feature = "async")]
    /// Read an image by its archive-relative path.
    pub async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        self.backend.read_image_by_name(filename).await
    }

    fn encode_thumbnail(image_data: &[u8]) -> Result<Vec<u8>, ArchiveError> {
        let img = decode_thumbnail_image(image_data, None)?;
        let thumbnail = img.resize(200, 200, image::imageops::FilterType::Lanczos3);
        let mut buffer = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut buffer, 80);
        encoder.encode_image(&thumbnail).map_err(|e| {
            ArchiveError::ImageProcessingError(format!("Failed to write thumbnail: {}", e))
        })?;
        Ok(buffer)
    }

    #[cfg(not(feature = "async"))]
    /// Read an image by its archive-relative path.
    pub fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        self.backend.read_image_by_name(filename)
    }

    #[cfg(feature = "async")]
    /// Read the image at a zero-based position in [`Self::list_images`].
    pub async fn read_image_by_index(&mut self, index: usize) -> Result<Vec<u8>, ArchiveError> {
        let filenames = self.list_images();
        if index < filenames.len() {
            self.read_image_by_name(&filenames[index]).await
        } else {
            Err(ArchiveError::IndexOutOfBounds)
        }
    }

    #[cfg(not(feature = "async"))]
    /// Read the image at a zero-based position in [`Self::list_images`].
    pub fn read_image_by_index(&mut self, index: usize) -> Result<Vec<u8>, ArchiveError> {
        let filenames = self.list_images();
        if index < filenames.len() {
            self.read_image_by_name(&filenames[index])
        } else {
            Err(ArchiveError::IndexOutOfBounds)
        }
    }

    /// Access the backend for operations not provided by this wrapper.
    pub fn as_trait_mut(&mut self) -> &mut dyn ImageArchiveTrait {
        self.backend.as_mut()
    }

    /// Mutably access the parsed manifest.
    pub fn manifest_mut(&mut self) -> &mut Manifest {
        &mut self.manifest
    }

    #[cfg(feature = "async")]
    /// Read the raw TOML manifest text.
    pub async fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        self.backend.read_manifest_string().await
    }

    #[cfg(not(feature = "async"))]
    /// Read the raw TOML manifest text.
    pub fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        self.backend.read_manifest_string()
    }

    #[cfg(feature = "async")]
    /// Read and parse the current manifest from the backend.
    pub async fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        self.backend.read_manifest().await
    }

    #[cfg(not(feature = "async"))]
    /// Read and parse the current manifest from the backend.
    pub fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        self.backend.read_manifest()
    }

    #[cfg(feature = "async")]
    /// Serialize and write a manifest through the backend.
    pub async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        self.backend.write_manifest(manifest).await?;
        self.manifest = manifest.clone();
        Ok(())
    }

    #[cfg(not(feature = "async"))]
    /// Serialize and write a manifest through the backend.
    pub fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        self.backend.write_manifest(manifest)?;
        self.manifest = manifest.clone();
        Ok(())
    }

    /// Return the original filesystem path.
    pub fn path(&self) -> &Path {
        self.path.as_path()
    }
}
