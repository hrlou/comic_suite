//! ZIP/CBZ backend and creation helpers.

use crate::error::ArchiveError;
use crate::is_supported_format;
use crate::prelude::*;

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use zip::read::ZipArchive;

/// Reads images and a manifest from a ZIP-compatible comic archive.
pub struct ZipImageArchive {
    path: PathBuf,
}

impl ZipImageArchive {
    /// Construct a backend for an existing archive path.
    pub fn new(path: &Path) -> Result<Self, ArchiveError> {
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    /// Create an empty CBZ containing a default manifest.
    pub fn create_from_path(path: &Path) -> Result<(), ArchiveError> {
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

        let file = File::create(path)?;
        let mut zip = ZipWriter::new(file);

        let options = FileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .unix_permissions(0o644);

        let manifest = Manifest::default();
        let manifest_str = toml::to_string_pretty(&manifest)
            .map_err(|e| ArchiveError::ManifestError(format!("Couldn't serialize: {}", e)))?;

        zip.start_file("manifest.toml", options)?;
        zip.write_all(manifest_str.as_bytes())?;

        zip.finish()?; // Closes the archive and flushes everything

        Ok(())
    }

    /// Synchronously read a file from the zip archive by name.
    pub fn read_file_by_name_sync(&self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        let mut file = zip.by_name(filename)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn rewrite_asset(&self, filename: &str, bytes: Option<&[u8]>) -> Result<(), ArchiveError> {
        validate_asset_name(filename)?;
        use std::fs::{File, remove_file, rename};
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        let temp_path = self.path.with_extension("asset-rebuild.tmp.zip");
        let mut temp_file = File::create(&temp_path)?;
        {
            let mut writer = ZipWriter::new(&mut temp_file);
            let options = FileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for index in 0..zip.len() {
                let mut file = zip.by_index(index)?;
                let name = file.name()?.into_owned();
                if name == filename {
                    continue;
                }
                writer.start_file(name, options)?;
                std::io::copy(&mut file, &mut writer)?;
            }
            if let Some(bytes) = bytes {
                writer.start_file(filename, options)?;
                writer.write_all(bytes)?;
            }
            writer.finish()?;
        }
        drop(zip);
        drop(temp_file);
        remove_file(&self.path)?;
        rename(&temp_path, &self.path)?;
        Ok(())
    }
}

fn validate_asset_name(filename: &str) -> Result<(), ArchiveError> {
    if filename.is_empty()
        || Path::new(filename)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(ArchiveError::Other(
            "Archive asset path must be a non-empty relative path".to_string(),
        ));
    }
    Ok(())
}

fn is_page_image(name: &str) -> bool {
    !name
        .split(['/', '\\'])
        .any(|component| component.starts_with("._"))
        && is_supported_format!(name)
}

#[cfg(feature = "async")]
#[async_trait::async_trait]
impl ImageArchiveTrait for ZipImageArchive {
    fn list_images(&self) -> Vec<String> {
        let file = match File::open(&self.path) {
            Ok(f) => f,
            Err(_) => return vec![],
        };
        let mut zip = match ZipArchive::new(file) {
            Ok(z) => z,
            Err(_) => return vec![],
        };

        let mut images = Vec::new();
        for i in 0..zip.len() {
            if let Ok(file) = zip.by_index(i) {
                let name = match file.name() {
                    Ok(name) => name.into_owned(),
                    Err(error) => {
                        log::warn!("Could not decode ZIP entry {i}: {error}");
                        continue;
                    }
                };
                if is_page_image(&name) {
                    images.push(name);
                }
            }
        }
        images.sort();
        images
    }

    fn supports_archive_assets(&self) -> bool {
        true
    }

    fn read_image_by_name_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        let mut file = zip.by_name(filename)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        match self.read_file_by_name_sync(filename) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ArchiveError::Zip(zip::result::ZipError::FileNotFound)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.rewrite_asset(filename, Some(bytes))
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        if self.read_archive_asset_sync(filename)?.is_some() {
            self.rewrite_asset(filename, None)?;
        }
        Ok(())
    }

    async fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        let path = self.path.clone();
        let filename = filename.to_owned();
        let bytes = bytes.to_vec();
        tokio::task::spawn_blocking(move || {
            ZipImageArchive { path }.rewrite_asset(&filename, Some(&bytes))
        })
        .await
        .map_err(|error| ArchiveError::Other(format!("Asset write task failed: {error}")))?
    }

    async fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        let path = self.path.clone();
        let filename = filename.to_owned();
        tokio::task::spawn_blocking(move || {
            let archive = ZipImageArchive { path };
            if archive.read_archive_asset_sync(&filename)?.is_some() {
                archive.rewrite_asset(&filename, None)?;
            }
            Ok(())
        })
        .await
        .map_err(|error| ArchiveError::Other(format!("Asset removal task failed: {error}")))?
    }

    async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let path = self.path.clone();
        let filename = filename.to_string();
        tokio::task::spawn_blocking(move || {
            let archive = ZipImageArchive { path };
            archive.read_file_by_name_sync(&filename)
        })
        .await
        .unwrap_or_else(|e| Err(ArchiveError::TaskFailed(format!("Join error: {e}"))))
    }

    async fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            let archive = ZipImageArchive { path };
            let buf = archive.read_file_by_name_sync("manifest.toml")?;
            String::from_utf8(buf)
                .map_err(|e| ArchiveError::ManifestError(format!("UTF-8 error: {e}")))
        })
        .await
        .unwrap_or_else(|e| Err(ArchiveError::TaskFailed(format!("Join error: {e}"))))
    }

    async fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let contents = self.read_manifest_string().await?;
        let manifest: Manifest = toml::from_str(&contents)
            .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
        Ok(manifest)
    }

    async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        let path = self.path.clone();
        let manifest = manifest.clone();
        tokio::task::spawn_blocking(move || {
            use std::fs::{File, remove_file, rename};
            use std::io::Write;
            use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

            let file = File::open(&path)?;
            let mut zip = ZipArchive::new(file)?;

            let temp_path = path.with_extension("rebuild.tmp.zip");
            let mut temp_file = File::create(&temp_path)?;

            {
                let mut writer = ZipWriter::new(&mut temp_file);
                let options =
                    FileOptions::default().compression_method(zip::CompressionMethod::Stored);

                for i in 0..zip.len() {
                    let mut file = zip.by_index(i)?;
                    let name = file.name()?.into_owned();

                    if name == "manifest.toml" {
                        continue;
                    }

                    writer.start_file(name.clone(), options)?;
                    std::io::copy(&mut file, &mut writer)?;
                }

                writer.start_file("manifest.toml", options)?;
                let toml = toml::to_string_pretty(&manifest)
                    .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
                writer.write_all(toml.as_bytes())?;
                writer.finish()?;
            }

            drop(zip);
            drop(temp_file);

            remove_file(&path).map_err(|e| {
                ArchiveError::ManifestError(format!("Failed to remove original file: {}", e))
            })?;

            rename(&temp_path, &path).map_err(|e| {
                ArchiveError::ManifestError(format!("Failed to rename temp file: {}", e))
            })?;

            Ok(())
        })
        .await
        .unwrap_or_else(|e| Err(ArchiveError::TaskFailed(format!("Join error: {e}"))))
    }
}

#[cfg(not(feature = "async"))]
impl ImageArchiveTrait for ZipImageArchive {
    /// List all image filenames in the ZIP archive.
    fn list_images(&self) -> Vec<String> {
        let file = match File::open(&self.path) {
            Ok(f) => f,
            Err(_) => return vec![],
        };
        let mut zip = match ZipArchive::new(file) {
            Ok(z) => z,
            Err(_) => return vec![],
        };

        let mut images = Vec::new();
        for i in 0..zip.len() {
            if let Ok(file) = zip.by_index(i) {
                let name = match file.name() {
                    Ok(name) => name.into_owned(),
                    Err(error) => {
                        log::warn!("Could not decode ZIP entry {i}: {error}");
                        continue;
                    }
                };
                if is_page_image(&name) {
                    images.push(name);
                }
            }
        }
        images.sort();
        images
    }

    fn supports_archive_assets(&self) -> bool {
        true
    }

    /// Extract and return the raw bytes of an image by filename.
    ///
    /// # Arguments
    ///
    /// * `filename` - The name of the image file within the archive.
    ///
    /// # Returns
    ///
    /// A vector of bytes containing the image data, or an `ArchiveError` on failure.
    fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        let mut file = zip.by_name(filename)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        match self.read_file_by_name_sync(filename) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ArchiveError::Zip(zip::result::ZipError::FileNotFound)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.rewrite_asset(filename, Some(bytes))
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        if self.read_archive_asset_sync(filename)?.is_some() {
            self.rewrite_asset(filename, None)?;
        }
        Ok(())
    }

    /// Read the manifest.toml file as a raw string from the ZIP archive.
    fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        let mut manifest_file = zip
            .by_name("manifest.toml")
            .map_err(|_| ArchiveError::ManifestError("Manifest not found".to_string()))?;
        let mut contents = String::new();
        manifest_file
            .read_to_string(&mut contents)
            .map_err(|e| ArchiveError::ManifestError(format!("Failed to read manifest: {}", e)))?;
        Ok(contents)
    }

    /// Read and parse the manifest from the ZIP archive.
    ///
    /// # Returns
    ///
    /// The parsed `Manifest` struct, or an `ArchiveError` if extraction or parsing fails.
    fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let contents = self.read_manifest_string()?;
        let manifest: Manifest = toml::from_str(&contents)
            .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
        Ok(manifest)
    }

    /// Write the manifest to the ZIP archive, replacing any existing manifest.
    ///
    /// # Arguments
    ///
    /// * `manifest` - The manifest to write.
    ///
    /// # Returns
    ///
    /// Returns `Ok(())` on success, or an `ArchiveError` if writing fails.
    fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        use std::fs::{File, remove_file, rename};
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

        log::info!("Opening zip file at {:?}", &self.path);
        let file = File::open(&self.path)?;
        let mut zip = ZipArchive::new(file)?;
        log::info!("Zip archive opened, contains {} entries", zip.len());

        // Prepare paths
        let temp_path = self.path.with_extension("rebuild.tmp.zip");
        log::info!("Creating temporary file at {:?}", temp_path);
        let mut temp_file = File::create(&temp_path)?;

        {
            let mut writer = ZipWriter::new(&mut temp_file);
            let options = FileOptions::default().compression_method(zip::CompressionMethod::Stored);

            // Copy existing entries, skipping manifest.toml
            for i in 0..zip.len() {
                let mut file = zip.by_index(i)?;
                let name = file.name()?.into_owned();

                log::info!("Processing entry: {}", name);

                if name == "manifest.toml" {
                    log::info!("Skipping old manifest.toml");
                    continue;
                }

                writer.start_file(name.clone(), options)?;
                std::io::copy(&mut file, &mut writer)?;
                log::info!("Copied entry: {}", name);
            }

            // Write new manifest.toml
            log::info!("Writing new manifest.toml");
            writer.start_file("manifest.toml", options)?;
            let toml = toml::to_string_pretty(manifest)
                .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
            writer.write_all(toml.as_bytes())?;
            writer.finish()?;
            log::info!("Finished writing new manifest.toml");
        }

        drop(zip);
        // Close temp_file before renaming
        drop(temp_file);

        // Remove the original file
        log::info!("Removing original file {:?}", &self.path);
        remove_file(&self.path).map_err(|e| {
            log::error!("Failed to remove original file: {}", e);
            ArchiveError::ManifestError(format!("Failed to remove original file: {}", e))
        })?;

        // Rename temp file to original path
        log::info!("Renaming {:?} to {:?}", temp_path, &self.path);
        rename(&temp_path, &self.path).map_err(|e| {
            log::error!("Failed to rename temp file: {}", e);
            ArchiveError::ManifestError(format!("Failed to rename temp file: {}", e))
        })?;

        log::info!("Manifest successfully written to {:?}", &self.path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

    fn create_test_archive(path: &Path) {
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = FileOptions::default();
        let manifest = toml::to_string(&Manifest::default()).unwrap();

        writer.start_file("manifest.toml", options).unwrap();
        writer.write_all(manifest.as_bytes()).unwrap();
        writer.start_file("001.png", options).unwrap();
        writer.write_all(b"page").unwrap();
        writer.finish().unwrap();
    }

    #[cfg(feature = "async")]
    #[tokio::test]
    async fn archive_assets_are_persisted_without_becoming_pages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.cbz");
        create_test_archive(&path);
        let mut archive = ZipImageArchive::new(&path).unwrap();

        archive
            .write_archive_asset_sync("._thumbs/page.jpg", b"thumbnail")
            .unwrap();
        assert_eq!(archive.list_images(), vec!["001.png"]);
        assert_eq!(
            archive
                .read_archive_asset_sync("._thumbs/page.jpg")
                .unwrap(),
            Some(b"thumbnail".to_vec())
        );
        archive
            .remove_archive_asset_sync("._thumbs/page.jpg")
            .unwrap();
        assert!(
            archive
                .read_archive_asset_sync("._thumbs/page.jpg")
                .unwrap()
                .is_none()
        );

        let mut manifest = Manifest::default();
        manifest.meta.title = "Updated title".to_string();
        archive.write_manifest(&manifest).await.unwrap();
        assert_eq!(
            archive.read_manifest().await.unwrap().meta.title,
            "Updated title"
        );
    }

    #[cfg(not(feature = "async"))]
    #[test]
    fn archive_assets_are_persisted_without_becoming_pages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.cbz");
        create_test_archive(&path);
        let mut archive = ZipImageArchive::new(&path).unwrap();

        archive
            .write_archive_asset_sync("._thumbs/page.jpg", b"thumbnail")
            .unwrap();
        assert_eq!(archive.list_images(), vec!["001.png"]);
        assert_eq!(
            archive
                .read_archive_asset_sync("._thumbs/page.jpg")
                .unwrap(),
            Some(b"thumbnail".to_vec())
        );
        archive
            .remove_archive_asset_sync("._thumbs/page.jpg")
            .unwrap();
        assert!(
            archive
                .read_archive_asset_sync("._thumbs/page.jpg")
                .unwrap()
                .is_none()
        );

        let mut manifest = Manifest::default();
        manifest.meta.title = "Updated title".to_string();
        archive.write_manifest(&manifest).unwrap();
        assert_eq!(archive.read_manifest().unwrap().meta.title, "Updated title");
    }
}
