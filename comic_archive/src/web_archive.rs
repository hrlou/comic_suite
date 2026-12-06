//! Remote-page backend wrapper with in-memory or temporary-file caching.

use crate::prelude::*;
use directories::ProjectDirs;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tempfile::{NamedTempFile, TempDir};

const USER_AGENT: &str = concat!("ComicSuite/", env!("CARGO_PKG_VERSION"));

fn image_referer(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }

    Some(format!("{}/", parsed.origin().ascii_serialization()))
}

/// Adds URL-backed pages, caching, and network statistics to another backend.
pub struct WebImageArchive<T> {
    /// Local archive backend used for manifest access and page ordering.
    pub inner: T,
    /// Manifest that supplies external page URLs.
    pub manifest: Manifest,
    #[cfg(feature = "async")]
    client: reqwest::Client,
    cache_dir: Option<TempDir>,
    cached_images: std::sync::Arc<Mutex<HashMap<String, CachedImage>>>,
    monitor: WebCacheMonitor,
}

pub(crate) enum CachedImage {
    File { path: PathBuf, size_bytes: u64 },
    Memory(Vec<u8>),
}

struct ActiveRequestGuard(std::sync::Arc<AtomicU64>);

impl WebCacheMonitor {
    /// Remove cached web images. Downloads already in progress may refill the cache.
    pub fn clear(&self) -> Result<(), ArchiveError> {
        let entries = self.entries.upgrade().ok_or_else(|| {
            ArchiveError::InvalidState("Web image cache is no longer available".into())
        })?;
        let mut entries = entries
            .lock()
            .map_err(|_| ArchiveError::PoisonedResource("web image cache".into()))?;
        let mut error = None;
        entries.retain(|_, entry| {
            let size = match entry {
                CachedImage::File { path, size_bytes } => {
                    if let Err(err) = fs::remove_file(&*path)
                        && err.kind() != std::io::ErrorKind::NotFound
                    {
                        if error.is_none() {
                            error = Some(format!("Could not remove {}: {err}", path.display()));
                        }
                        return true;
                    }
                    *size_bytes
                }
                CachedImage::Memory(bytes) => bytes.len() as u64,
            };
            self.cached_images.fetch_sub(1, Ordering::Relaxed);
            self.cached_bytes.fetch_sub(size, Ordering::Relaxed);
            false
        });
        if let Some(error) = error {
            return Err(ArchiveError::IoError(error));
        }
        Ok(())
    }
}

impl ActiveRequestGuard {
    fn new(active_requests: &std::sync::Arc<AtomicU64>) -> Self {
        active_requests.fetch_add(1, Ordering::Relaxed);
        Self(std::sync::Arc::clone(active_requests))
    }
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl<T> WebImageArchive<T> {
    /// Wrap a backend using the default temporary-file cache.
    pub fn new(inner: T, manifest: Manifest) -> Result<Self, ArchiveError> {
        Self::new_with_temp_files(inner, manifest, true)
    }

    /// Wrap a backend and choose whether cached images use temporary files.
    pub fn new_with_temp_files(
        inner: T,
        manifest: Manifest,
        use_temp_files: bool,
    ) -> Result<Self, ArchiveError> {
        #[cfg(feature = "async")]
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|error| ArchiveError::NetworkError(error.to_string()))?;
        let cache_dir = if use_temp_files {
            let project_dirs =
                ProjectDirs::from("com", "comic-suite", "Comic Suite").ok_or_else(|| {
                    ArchiveError::InvalidState(
                        "Unable to determine application cache directory".into(),
                    )
                })?;
            fs::create_dir_all(project_dirs.cache_dir())?;
            Some(
                tempfile::Builder::new()
                    .prefix("web-archive-")
                    .tempdir_in(project_dirs.cache_dir())?,
            )
        } else {
            None
        };
        let cached_images = std::sync::Arc::new(Mutex::new(HashMap::new()));
        let monitor = WebCacheMonitor {
            network_bytes_downloaded: std::sync::Arc::new(AtomicU64::new(0)),
            active_requests: std::sync::Arc::new(AtomicU64::new(0)),
            cached_images: std::sync::Arc::new(AtomicU64::new(0)),
            cached_bytes: std::sync::Arc::new(AtomicU64::new(0)),
            cache_directory: cache_dir
                .as_ref()
                .map(|directory| directory.path().to_path_buf()),
            entries: std::sync::Arc::downgrade(&cached_images),
        };

        Ok(Self {
            inner,
            manifest,
            #[cfg(feature = "async")]
            client,
            cache_dir,
            cached_images,
            monitor,
        })
    }

    fn read_cached_image(&self, url: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        let mut cached_images = self
            .cached_images
            .lock()
            .map_err(|_| ArchiveError::PoisonedResource("web image cache".into()))?;
        let Some(cached) = cached_images.get(url) else {
            return Ok(None);
        };

        match cached {
            CachedImage::File { path, .. } => match fs::read(path) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    if let Some(CachedImage::File { size_bytes, .. }) = cached_images.remove(url) {
                        self.monitor.cached_images.fetch_sub(1, Ordering::Relaxed);
                        self.monitor
                            .cached_bytes
                            .fetch_sub(size_bytes, Ordering::Relaxed);
                    }
                    Ok(None)
                }
                Err(error) => Err(error.into()),
            },
            CachedImage::Memory(bytes) => Ok(Some(bytes.clone())),
        }
    }

    fn cache_image(&self, url: &str, bytes: Vec<u8>) -> Result<Vec<u8>, ArchiveError> {
        let mut cached_images = self
            .cached_images
            .lock()
            .map_err(|_| ArchiveError::PoisonedResource("web image cache".into()))?;

        if let Some(cached) = cached_images.get(url) {
            match cached {
                CachedImage::File { path, .. } => match fs::read(path) {
                    Ok(cached) => return Ok(cached),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        if let Some(CachedImage::File { size_bytes, .. }) =
                            cached_images.remove(url)
                        {
                            self.monitor.cached_images.fetch_sub(1, Ordering::Relaxed);
                            self.monitor
                                .cached_bytes
                                .fetch_sub(size_bytes, Ordering::Relaxed);
                        }
                    }
                    Err(error) => return Err(error.into()),
                },
                CachedImage::Memory(cached) => return Ok(cached.clone()),
            }
        }

        let cached = if let Some(cache_dir) = &self.cache_dir {
            let mut cached_file = NamedTempFile::new_in(cache_dir.path())?;
            cached_file.write_all(&bytes)?;
            let (_, path) = cached_file.keep().map_err(|error| error.error)?;
            CachedImage::File {
                path,
                size_bytes: bytes.len() as u64,
            }
        } else {
            CachedImage::Memory(bytes.clone())
        };
        let size_bytes = bytes.len() as u64;
        cached_images.insert(url.to_owned(), cached);
        self.monitor.cached_images.fetch_add(1, Ordering::Relaxed);
        self.monitor
            .cached_bytes
            .fetch_add(size_bytes, Ordering::Relaxed);

        Ok(bytes)
    }

    fn page_is_stored_locally(&self, source: &str) -> bool
    where
        T: ImageArchiveTrait,
    {
        self.inner.supports_archive_assets()
            && self
                .manifest
                .pages
                .iter()
                .find(|page| page.filename == source)
                .is_some_and(|page| page.store_locally)
    }

    fn add_remote_pages(&self, images: &mut Vec<String>) {
        for page in &self.manifest.pages {
            if crate::model::is_remote_source(&page.filename) && !images.contains(&page.filename) {
                images.push(page.filename.clone());
            }
        }
        if let Some(external_pages) = &self.manifest.external_pages {
            for url in &external_pages.urls {
                if !images.contains(url) {
                    images.push(url.clone());
                }
            }
        }
    }

    fn clear_cached(&mut self, source: &str) -> Result<(), ArchiveError> {
        let mut cached_images = self
            .cached_images
            .lock()
            .map_err(|_| ArchiveError::PoisonedResource("web image cache".into()))?;
        if let Some(cached) = cached_images.remove(source) {
            let size_bytes = match cached {
                CachedImage::File { path, size_bytes } => {
                    fs::remove_file(path)?;
                    size_bytes
                }
                CachedImage::Memory(bytes) => bytes.len() as u64,
            };
            self.monitor.cached_images.fetch_sub(1, Ordering::Relaxed);
            self.monitor
                .cached_bytes
                .fetch_sub(size_bytes, Ordering::Relaxed);
        }
        Ok(())
    }
}

#[cfg(feature = "async")]
#[async_trait::async_trait]
impl<T: ImageArchiveTrait + Send + Sync> ImageArchiveTrait for WebImageArchive<T> {
    fn list_images(&self) -> Vec<String> {
        let mut images = self.inner.list_images();
        self.add_remote_pages(&mut images);
        images
    }

    fn supports_archive_assets(&self) -> bool {
        self.inner.supports_archive_assets()
    }

    fn network_bytes_downloaded(&self) -> u64 {
        self.monitor.snapshot().network_bytes_downloaded
    }

    fn web_cache_stats(&self) -> Result<Option<WebCacheStats>, ArchiveError> {
        Ok(Some(self.monitor.snapshot()))
    }

    fn web_cache_monitor(&self) -> Option<WebCacheMonitor> {
        Some(self.monitor.clone())
    }

    fn read_image_by_name_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        if !crate::model::is_remote_source(filename) {
            return self.inner.read_image_by_name_sync(filename);
        }
        let store_locally = self.page_is_stored_locally(filename);
        let snapshot_path = crate::model::remote_page_snapshot_path(filename);
        if store_locally && let Some(bytes) = self.inner.read_archive_asset_sync(&snapshot_path)? {
            return Ok(bytes);
        }
        if let Some(bytes) = self.read_cached_image(filename)? {
            if store_locally {
                self.inner
                    .write_archive_asset_sync(&snapshot_path, &bytes)?;
            }
            return Ok(bytes);
        }

        let _active_request = ActiveRequestGuard::new(&self.monitor.active_requests);
        let client = reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| ArchiveError::NetworkError(e.to_string()))?;
        let mut request = client.get(filename);
        if let Some(referer) = image_referer(filename) {
            request = request.header(reqwest::header::REFERER, referer);
        }
        let mut resp = request.send().map_err(|e| {
            ArchiveError::NetworkError(format!("Failed to GET {}: {}", filename, e))
        })?;

        if !resp.status().is_success() {
            return Err(ArchiveError::NetworkError(format!(
                "HTTP error {} for {}",
                resp.status(),
                filename
            )));
        }

        let mut bytes = Vec::new();
        let mut chunk = [0; 16 * 1024];
        loop {
            let count = resp.read(&mut chunk).map_err(|e| {
                ArchiveError::NetworkError(format!("Failed to read bytes from {}: {}", filename, e))
            })?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
            self.monitor
                .network_bytes_downloaded
                .fetch_add(count as u64, Ordering::Relaxed);
        }

        let bytes = self.cache_image(filename, bytes)?;
        if store_locally {
            self.inner
                .write_archive_asset_sync(&snapshot_path, &bytes)?;
        }
        Ok(bytes)
    }

    async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        if !crate::model::is_remote_source(filename) {
            return self.inner.read_image_by_name(filename).await;
        }
        let store_locally = self.page_is_stored_locally(filename);
        let snapshot_path = crate::model::remote_page_snapshot_path(filename);
        if store_locally && let Some(bytes) = self.inner.read_archive_asset_sync(&snapshot_path)? {
            return Ok(bytes);
        }
        if let Some(bytes) = self.read_cached_image(filename)? {
            if store_locally {
                self.inner
                    .write_archive_asset(&snapshot_path, &bytes)
                    .await?;
            }
            return Ok(bytes);
        }

        let _active_request = ActiveRequestGuard::new(&self.monitor.active_requests);
        let mut request = self.client.get(filename);
        if let Some(referer) = image_referer(filename) {
            request = request.header(reqwest::header::REFERER, referer);
        }
        let mut resp = request.send().await.map_err(|e| {
            ArchiveError::NetworkError(format!("Failed to GET {}: {}", filename, e))
        })?;

        if !resp.status().is_success() {
            return Err(ArchiveError::NetworkError(format!(
                "HTTP error {} for {}",
                resp.status(),
                filename
            )));
        }

        let mut bytes = Vec::new();
        loop {
            let chunk = resp.chunk().await.map_err(|e| {
                ArchiveError::NetworkError(format!("Failed to read bytes from {}: {}", filename, e))
            })?;
            let Some(chunk) = chunk else {
                break;
            };
            self.monitor
                .network_bytes_downloaded
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);
            bytes.extend_from_slice(&chunk);
        }

        let bytes = self.cache_image(filename, bytes)?;
        if store_locally {
            self.inner
                .write_archive_asset(&snapshot_path, &bytes)
                .await?;
        }
        Ok(bytes)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        self.inner.read_archive_asset_sync(filename)
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.inner.write_archive_asset_sync(filename, bytes)
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.inner.remove_archive_asset_sync(filename)
    }

    async fn write_archive_asset(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.inner.write_archive_asset(filename, bytes).await
    }

    async fn remove_archive_asset(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.inner.remove_archive_asset(filename).await
    }

    fn clear_cached_image(&mut self, source: &str) -> Result<(), ArchiveError> {
        self.clear_cached(source)
    }

    async fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        self.inner.read_manifest_string().await
    }

    async fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        self.inner
            .read_manifest()
            .await
            .or_else(|_| Ok(self.manifest.clone()))
    }

    async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        self.inner.write_manifest(manifest).await?;
        self.manifest = manifest.clone();
        Ok(())
    }
}

#[cfg(not(feature = "async"))]
impl<T: ImageArchiveTrait> ImageArchiveTrait for WebImageArchive<T> {
    fn list_images(&self) -> Vec<String> {
        let mut images = self.inner.list_images();
        self.add_remote_pages(&mut images);
        images
    }

    fn supports_archive_assets(&self) -> bool {
        self.inner.supports_archive_assets()
    }

    fn network_bytes_downloaded(&self) -> u64 {
        self.monitor.snapshot().network_bytes_downloaded
    }

    fn web_cache_stats(&self) -> Result<Option<WebCacheStats>, ArchiveError> {
        Ok(Some(self.monitor.snapshot()))
    }

    fn web_cache_monitor(&self) -> Option<WebCacheMonitor> {
        Some(self.monitor.clone())
    }

    fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        if !crate::model::is_remote_source(filename) {
            return self.inner.read_image_by_name(filename);
        }
        let store_locally = self.page_is_stored_locally(filename);
        let snapshot_path = crate::model::remote_page_snapshot_path(filename);
        if store_locally && let Some(bytes) = self.inner.read_archive_asset_sync(&snapshot_path)? {
            return Ok(bytes);
        }
        if let Some(bytes) = self.read_cached_image(filename)? {
            if store_locally {
                self.inner
                    .write_archive_asset_sync(&snapshot_path, &bytes)?;
            }
            return Ok(bytes);
        }

        let _active_request = ActiveRequestGuard::new(&self.monitor.active_requests);
        let client = reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| ArchiveError::NetworkError(e.to_string()))?;
        let mut request = client.get(filename);
        if let Some(referer) = image_referer(filename) {
            request = request.header(reqwest::header::REFERER, referer);
        }
        let mut resp = request.send().map_err(|e| {
            ArchiveError::NetworkError(format!("Failed to GET {}: {}", filename, e))
        })?;

        if !resp.status().is_success() {
            return Err(ArchiveError::NetworkError(format!(
                "HTTP error {} for {}",
                resp.status(),
                filename
            )));
        }

        let mut bytes = Vec::new();
        let mut chunk = [0; 16 * 1024];
        loop {
            let count = resp.read(&mut chunk).map_err(|e| {
                ArchiveError::NetworkError(format!("Failed to read bytes from {}: {}", filename, e))
            })?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
            self.monitor
                .network_bytes_downloaded
                .fetch_add(count as u64, Ordering::Relaxed);
        }

        let bytes = self.cache_image(filename, bytes)?;
        if store_locally {
            self.inner
                .write_archive_asset_sync(&snapshot_path, &bytes)?;
        }
        Ok(bytes)
    }

    fn read_archive_asset_sync(&self, filename: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        self.inner.read_archive_asset_sync(filename)
    }

    fn write_archive_asset_sync(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), ArchiveError> {
        self.inner.write_archive_asset_sync(filename, bytes)
    }

    fn remove_archive_asset_sync(&mut self, filename: &str) -> Result<(), ArchiveError> {
        self.inner.remove_archive_asset_sync(filename)
    }

    fn clear_cached_image(&mut self, source: &str) -> Result<(), ArchiveError> {
        self.clear_cached(source)
    }

    fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        self.inner.read_manifest_string()
    }

    fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        self.inner
            .read_manifest()
            .or_else(|_| Ok(self.manifest.clone()))
    }

    fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        self.inner.write_manifest(manifest)?;
        self.manifest = manifest.clone();
        Ok(())
    }
}

#[cfg(all(test, feature = "async"))]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[tokio::test]
    async fn downloaded_images_are_cached_in_the_session_directory() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request).to_ascii_lowercase();
            assert!(request.contains(&format!("referer: http://{address}/")));
            let body = b"web comic page";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
        });

        let inner = crate::ZipImageArchive::new(std::path::Path::new("unused.cbz")).unwrap();
        let mut archive = WebImageArchive::new(inner, Manifest::default()).unwrap();
        let url = format!("http://{address}/page.png?download=1");

        let downloaded = archive.read_image_by_name(&url).await.unwrap();
        let cached = archive.read_image_by_name_sync(&url).unwrap();

        assert_eq!(downloaded, b"web comic page");
        assert_eq!(cached, downloaded);
        assert_eq!(
            archive.network_bytes_downloaded(),
            b"web comic page".len() as u64
        );
        let stats = archive.web_cache_stats().unwrap().unwrap();
        assert_eq!(stats.cached_images, 1);
        assert_eq!(stats.cached_bytes, b"web comic page".len() as u64);
        assert!(stats.cache_directory.is_some());
        let cached_path = match archive.cached_images.lock().unwrap().get(&url).unwrap() {
            CachedImage::File { path, .. } => path.clone(),
            CachedImage::Memory(_) => panic!("disk-backed cache should store image paths"),
        };
        assert!(cached_path.starts_with(archive.cache_dir.as_ref().unwrap().path()));
        assert_eq!(fs::read(cached_path).unwrap(), downloaded);
        server.join().unwrap();
    }

    #[test]
    fn in_memory_cache_keeps_downloaded_images_for_reuse() {
        let inner = crate::ZipImageArchive::new(std::path::Path::new("unused.cbz")).unwrap();
        let archive =
            WebImageArchive::new_with_temp_files(inner, Manifest::default(), false).unwrap();
        let monitor = archive.web_cache_monitor().unwrap();
        let url = "https://example.com/page.png";
        let bytes = b"web comic page".to_vec();

        assert_eq!(archive.cache_image(url, bytes.clone()).unwrap(), bytes);
        assert_eq!(archive.read_cached_image(url).unwrap(), Some(bytes.clone()));
        assert!(archive.cache_dir.is_none());
        assert!(matches!(
            archive.cached_images.lock().unwrap().get(url),
            Some(CachedImage::Memory(_))
        ));
        assert_eq!(archive.network_bytes_downloaded(), 0);
        let stats = archive.web_cache_stats().unwrap().unwrap();
        assert_eq!(stats.cached_images, 1);
        assert_eq!(stats.cached_bytes, bytes.len() as u64);
        assert!(stats.cache_directory.is_none());
        let live_stats = monitor.snapshot();
        assert_eq!(live_stats.network_bytes_downloaded, 0);
        assert_eq!(live_stats.cached_images, 1);
        assert_eq!(live_stats.cached_bytes, bytes.len() as u64);
    }

    #[test]
    fn monitor_clears_memory_and_file_caches_without_resetting_network_counters() {
        for file_backed in [false, true] {
            let inner = crate::ZipImageArchive::new(std::path::Path::new("unused.cbz")).unwrap();
            let mut archive =
                WebImageArchive::new_with_temp_files(inner, Manifest::default(), false).unwrap();
            if file_backed {
                archive.cache_dir = Some(tempfile::tempdir().unwrap());
            }
            let url = "https://example.com/page.png";
            archive.cache_image(url, b"image".to_vec()).unwrap();
            archive
                .monitor
                .network_bytes_downloaded
                .store(123, Ordering::Relaxed);
            let path = match archive.cached_images.lock().unwrap().get(url).unwrap() {
                CachedImage::File { path, .. } => Some(path.clone()),
                CachedImage::Memory(_) => None,
            };
            let monitor = archive.web_cache_monitor().unwrap();
            monitor.clear().unwrap();
            assert_eq!(archive.read_cached_image(url).unwrap(), None);
            assert_eq!(monitor.snapshot().cached_images, 0);
            assert_eq!(monitor.snapshot().cached_bytes, 0);
            assert_eq!(monitor.snapshot().network_bytes_downloaded, 123);
            if let Some(path) = path {
                assert!(!path.exists());
            }
            archive.cache_image(url, b"new".to_vec()).unwrap();
            assert_eq!(monitor.snapshot().cached_bytes, 3);
        }
    }

    #[test]
    fn monitor_clear_reports_file_errors_and_retains_failed_entries() {
        let inner = crate::ZipImageArchive::new(std::path::Path::new("unused.cbz")).unwrap();
        let archive =
            WebImageArchive::new_with_temp_files(inner, Manifest::default(), false).unwrap();
        let directory = tempfile::tempdir().unwrap();
        archive.cached_images.lock().unwrap().insert(
            "bad".to_owned(),
            CachedImage::File {
                path: directory.path().to_owned(),
                size_bytes: 7,
            },
        );
        archive.monitor.cached_images.store(1, Ordering::Relaxed);
        archive.monitor.cached_bytes.store(7, Ordering::Relaxed);
        assert!(archive.monitor.clear().is_err());
        assert_eq!(archive.monitor.snapshot().cached_images, 1);
        assert_eq!(archive.monitor.snapshot().cached_bytes, 7);
    }

    #[test]
    fn monitor_does_not_keep_cache_alive_after_archive_closes() {
        let inner = crate::ZipImageArchive::new(std::path::Path::new("unused.cbz")).unwrap();
        let archive =
            WebImageArchive::new_with_temp_files(inner, Manifest::default(), false).unwrap();
        archive
            .cache_image("https://example.com/page", vec![1, 2, 3])
            .unwrap();
        let monitor = archive.web_cache_monitor().unwrap();
        drop(archive);
        assert!(monitor.clear().is_err());
    }

    #[test]
    fn image_referer_uses_only_the_url_origin() {
        assert_eq!(
            image_referer("https://images.example.com/path/page.jpg?token=secret"),
            Some("https://images.example.com/".to_owned())
        );
        assert_eq!(image_referer("file:///page.jpg"), None);
    }
}
