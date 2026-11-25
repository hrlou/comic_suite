//! Backend for comics stored as image files in a directory.

#[cfg(not(feature = "async"))]
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::error::ArchiveError;
use crate::model::Manifest;
use crate::{ImageArchiveTrait, is_supported_format};

/// Reads supported image files and `manifest.toml` from a folder.
pub struct FolderImageArchive {
    pub path: PathBuf,
}

impl FolderImageArchive {
    /// Construct a backend after verifying that `path` is a directory.
    pub fn new(path: &Path) -> Result<Self, ArchiveError> {
        if !path.is_dir() {
            return Err(ArchiveError::UnsupportedArchive);
        }
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    fn manifest_path(&self) -> PathBuf {
        self.path.join("manifest.toml")
    }

    fn asset_path(&self, filename: &str) -> Result<PathBuf, ArchiveError> {
        let relative = Path::new(filename);
        if filename.is_empty()
            || relative
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(ArchiveError::Other(
                "Archive asset path must be a non-empty relative path".to_string(),
            ));
        }
        Ok(self.path.join(relative))
    }
}

#[cfg(feature = "async")]
#[async_trait::async_trait]
impl ImageArchiveTrait for FolderImageArchive {
    fn list_images(&self) -> Vec<String> {
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    if is_supported_format!(&name) {
                        files.push(name);
                    }
                }
            }
        }
        files.sort();
        files
    }

    fn supports_archive_assets(&self) -> bool {
        true
    }

    fn read_image_by_name_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let img_path = self.path.join(filename);
        let mut file = std::fs::File::open(&img_path)
            .map_err(|e| ArchiveError::IoError(format!("Failed to open image: {}", e)))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| ArchiveError::IoError(format!("Failed to read image: {}", e)))?;
        Ok(buf)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        let path = self.asset_path(filename)?;
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        let path = self.asset_path(filename)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        let path = self.asset_path(filename)?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        use tokio::fs;

        let path = self.asset_path(filename)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await?;
        }
        fs::write(path, bytes).await?;
        Ok(())
    }

    async fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        match tokio::fs::remove_file(self.asset_path(filename)?).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        use tokio::fs::File;
        use tokio::io::AsyncReadExt;

        let img_path = self.path.join(filename);
        let mut file = File::open(&img_path)
            .await
            .map_err(|e| ArchiveError::IoError(format!("Failed to open image: {}", e)))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .await
            .map_err(|e| ArchiveError::IoError(format!("Failed to read image: {}", e)))?;
        Ok(buf)
    }

    async fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        use tokio::fs::File;
        use tokio::io::AsyncReadExt;

        let manifest_path = self.manifest_path();
        let mut file = File::open(&manifest_path)
            .await
            .map_err(|_| ArchiveError::ManifestNotFound)?;
        let mut s = String::new();
        file.read_to_string(&mut s)
            .await
            .map_err(|e| ArchiveError::IoError(format!("Failed to read manifest: {}", e)))?;
        Ok(s)
    }

    async fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let s = self.read_manifest_string().await?;
        toml::from_str(&s).map_err(|e| ArchiveError::ManifestParseError(e.to_string()))
    }

    async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        use tokio::fs;
        let manifest_path = self.manifest_path();
        let s = toml::to_string_pretty(manifest)
            .map_err(|e| ArchiveError::ManifestParseError(e.to_string()))?;
        fs::write(&manifest_path, s)
            .await
            .map_err(|e| ArchiveError::IoError(format!("Failed to write manifest: {}", e)))
    }
}

#[cfg(not(feature = "async"))]
impl ImageArchiveTrait for FolderImageArchive {
    fn list_images(&self) -> Vec<String> {
        let mut files = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    if is_supported_format!(&name) {
                        files.push(name);
                    }
                }
            }
        }
        files.sort();
        files
    }

    fn supports_archive_assets(&self) -> bool {
        true
    }

    fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let img_path = self.path.join(filename);
        let mut file = std::fs::File::open(&img_path)
            .map_err(|e| ArchiveError::IoError(format!("Failed to open image: {}", e)))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| ArchiveError::IoError(format!("Failed to read image: {}", e)))?;
        Ok(buf)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        let path = self.asset_path(filename)?;
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        let path = self.asset_path(filename)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
        Ok(())
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        let path = self.asset_path(filename)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        let manifest_path = self.manifest_path();
        let mut file =
            fs::File::open(&manifest_path).map_err(|_| ArchiveError::ManifestNotFound)?;
        let mut s = String::new();
        file.read_to_string(&mut s)
            .map_err(|e| ArchiveError::IoError(format!("Failed to read manifest: {}", e)))?;
        Ok(s)
    }

    fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let s = self.read_manifest_string()?;
        toml::from_str(&s).map_err(|e| ArchiveError::ManifestParseError(e.to_string()))
    }

    fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        let manifest_path = self.manifest_path();
        let s = toml::to_string_pretty(manifest)
            .map_err(|e| ArchiveError::ManifestParseError(e.to_string()))?;
        fs::write(&manifest_path, s)
            .map_err(|e| ArchiveError::IoError(format!("Failed to write manifest: {}", e)))
    }
}
