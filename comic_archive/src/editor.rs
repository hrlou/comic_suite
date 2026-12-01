//! Shared comic creation and editing operations used by the reader and CLI.

use crate::{ImageArchive, ZipImageArchive, error::ArchiveError, model::*};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

/// Edits a draft manifest while writing any associated comic assets.
pub struct ComicEditor<'a> {
    archive: &'a mut ImageArchive,
    draft: &'a mut Manifest,
}

impl<'a> ComicEditor<'a> {
    /// Create an editor over an archive and caller-owned manifest draft.
    pub fn new(archive: &'a mut ImageArchive, draft: &'a mut Manifest) -> Self {
        let mut filenames = archive.list_images();
        for page in &draft.pages {
            if is_remote_source(&page.filename) && !filenames.contains(&page.filename) {
                filenames.push(page.filename.clone());
            }
        }
        draft.synchronize_pages(&filenames);
        Self { archive, draft }
    }

    /// Mutably access the current draft manifest.
    pub fn manifest_mut(&mut self) -> &mut Manifest {
        self.draft
    }

    /// Add image bytes to the archive and append their page record to the draft.
    pub async fn add_local_page(&mut self, bytes: &[u8]) -> Result<String, ArchiveError> {
        let extension = image_extension(bytes)?;
        let source =
            next_local_page_source(self.draft, &self.archive.backend.list_images(), &extension);
        self.archive.write_archive_asset(&source, bytes).await?;
        self.draft.pages.push(PageMetadata {
            filename: source.clone(),
            ..PageMetadata::default()
        });
        Ok(source)
    }

    /// Add a direct HTTP(S) image URL to the manifest without downloading it.
    pub fn add_remote_page(&mut self, source: &str) -> Result<(), ArchiveError> {
        validate_remote_source(source)?;
        if self.draft.pages.iter().any(|page| page.filename == source) {
            return Err(ArchiveError::Other(
                "That URL is already listed as a comic page.".into(),
            ));
        }
        self.draft.pages.push(PageMetadata {
            filename: source.to_owned(),
            ..PageMetadata::default()
        });
        Ok(())
    }

    /// Download a URL-backed image into the comic and add it as a local page.
    pub async fn download_remote_page(&mut self, source: &str) -> Result<String, ArchiveError> {
        validate_remote_source(source)?;
        let bytes = self.archive.read_image_by_name(source).await?;
        self.add_local_page(&bytes).await
    }

    /// Toggle a URL page's persistent local snapshot in the caller's draft.
    pub async fn set_store_locally(
        &mut self,
        source: &str,
        store_locally: bool,
    ) -> Result<(), ArchiveError> {
        let page_index = self.remote_page_index(source)?;
        if store_locally {
            let bytes = self.archive.read_image_by_name(source).await?;
            image_extension(&bytes)?;
            self.archive
                .write_archive_asset(&remote_page_snapshot_path(source), &bytes)
                .await?;
        }
        self.draft.pages[page_index].store_locally = store_locally;
        Ok(())
    }

    /// Fetch a URL page again and replace its stored image snapshot.
    pub async fn refresh_local_copy(&mut self, source: &str) -> Result<(), ArchiveError> {
        let page_index = self.remote_page_index(source)?;
        self.archive.clear_cached_image(source)?;
        self.archive
            .remove_archive_asset(&remote_page_snapshot_path(source))
            .await?;
        self.archive
            .remove_archive_asset(&remote_page_thumbnail_path(source))
            .await?;

        let bytes = self.archive.read_image_by_name(source).await?;
        image_extension(&bytes)?;
        self.archive
            .write_archive_asset(&remote_page_snapshot_path(source), &bytes)
            .await?;
        self.draft.pages[page_index].store_locally = true;
        Ok(())
    }

    /// Move a page between zero-based positions in the draft.
    pub fn move_page(&mut self, from: usize, to: usize) -> Result<(), ArchiveError> {
        if !self.draft.move_page(from, to) {
            return Err(ArchiveError::IndexOutOfBounds);
        }
        Ok(())
    }

    /// Persist the draft and remove snapshots that are no longer enabled.
    pub async fn save(&mut self) -> Result<(), ArchiveError> {
        let old_pages = self.archive.manifest.pages.clone();
        self.archive.write_manifest(self.draft).await?;
        let obsolete_snapshots = old_pages
            .iter()
            .filter(|old_page| {
                old_page.store_locally
                    && !self.draft.pages.iter().any(|new_page| {
                        new_page.filename == old_page.filename && new_page.store_locally
                    })
            })
            .map(|page| remote_page_snapshot_path(&page.filename))
            .collect::<Vec<_>>();
        for path in obsolete_snapshots {
            self.archive.remove_archive_asset(&path).await?;
        }
        Ok(())
    }

    fn remote_page_index(&self, source: &str) -> Result<usize, ArchiveError> {
        if !is_remote_source(source) {
            return Err(ArchiveError::Other(
                "The source is not an HTTP or HTTPS page.".into(),
            ));
        }
        self.draft
            .pages
            .iter()
            .position(|page| page.filename == source)
            .ok_or_else(|| ArchiveError::Other("The URL is not a page in this comic.".into()))
    }
}

/// Create a new empty CBZ with a default manifest.
pub fn create_cbz(path: &Path) -> Result<(), ArchiveError> {
    ZipImageArchive::create_from_path(path)
}

/// Convert all comic pages to a CBZ without composing or changing page order.
///
/// URL-backed pages are downloaded and stored as local images in the output.
#[cfg(feature = "async")]
pub async fn convert_to_cbz(
    archive: &mut ImageArchive,
    output_path: &Path,
) -> Result<(), ArchiveError> {
    convert_to_cbz_with_progress(archive, output_path, |_, _| {}).await
}

/// Convert all pages to a CBZ and report `(completed_pages, total_pages)`.
#[cfg(feature = "async")]
pub async fn convert_to_cbz_with_progress(
    archive: &mut ImageArchive,
    output_path: &Path,
    mut progress: impl FnMut(usize, usize),
) -> Result<(), ArchiveError> {
    if output_path.exists() {
        return Err(ArchiveError::Other(format!(
            "The output file already exists: {}",
            output_path.display()
        )));
    }
    let sources = archive.list_images();
    if sources.is_empty() {
        return Err(ArchiveError::NoImages);
    }
    let output_path = output_path.to_path_buf();
    let parent = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temporary_file = tempfile::NamedTempFile::new_in(parent)?;
    let options = FileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(0o644);
    let old_manifest = archive.manifest.clone();
    let mut converted_pages = Vec::with_capacity(sources.len());
    {
        let mut writer = ZipWriter::new(temporary_file.as_file_mut());
        for (index, source) in sources.iter().enumerate() {
            progress(index, sources.len());
            let bytes = archive.read_image_by_name(source).await?;
            let extension = image_extension(&bytes)?;
            let output_source = format!("{:04}.{extension}", index + 1);
            writer.start_file(&output_source, options)?;
            writer.write_all(&bytes)?;

            let mut page = old_manifest
                .pages
                .iter()
                .find(|page| page.filename == *source)
                .cloned()
                .unwrap_or_default();
            page.filename = output_source;
            page.store_locally = false;
            converted_pages.push(page);
        }

        let mut manifest = old_manifest;
        manifest.pages = converted_pages;
        manifest.external_pages = None;
        manifest.meta.web_archive = false;
        let manifest = toml::to_string_pretty(&manifest)
            .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
        writer.start_file("manifest.toml", options)?;
        writer.write_all(manifest.as_bytes())?;
        writer.finish()?;
    }
    progress(sources.len(), sources.len());

    temporary_file
        .persist(&output_path)
        .map_err(|error| ArchiveError::Io(error.error))?;
    Ok(())
}

/// Choose an unused sibling CBZ path for converting a compressed comic.
pub fn default_cbz_output_path(source: &Path) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let stem = source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Comic");
    let preferred = parent.join(format!("{stem}.cbz"));
    if !preferred.exists() {
        return preferred;
    }
    for suffix in 1.. {
        let candidate = parent.join(format!("{stem} ({suffix}).cbz"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// Resolve the preferred supported image extension from validated image bytes.
pub fn image_extension(bytes: &[u8]) -> Result<String, ArchiveError> {
    image::load_from_memory(bytes)
        .map_err(|error| ArchiveError::ImageProcessingError(error.to_string()))?;
    let format = image::guess_format(bytes)
        .map_err(|error| ArchiveError::ImageProcessingError(error.to_string()))?;
    format
        .extensions_str()
        .first()
        .copied()
        .filter(|extension| matches!(*extension, "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp"))
        .map(str::to_owned)
        .ok_or_else(|| ArchiveError::ImageProcessingError("Unsupported image format".into()))
}

fn validate_remote_source(source: &str) -> Result<(), ArchiveError> {
    if is_remote_source(source) {
        Ok(())
    } else {
        Err(ArchiveError::Other(
            "Enter a valid HTTP or HTTPS image URL.".into(),
        ))
    }
}

fn next_local_page_source(manifest: &Manifest, archive_sources: &[String], ext: &str) -> String {
    let mut index = 1;
    loop {
        let candidate = format!("page-{index:04}.{ext}");
        if !archive_sources.contains(&candidate)
            && !manifest.pages.iter().any(|page| page.filename == candidate)
        {
            return candidate;
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};
    use std::io::Cursor;

    fn png_image() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[tokio::test]
    async fn shared_editor_adds_pages_and_conversion_preserves_manifest_metadata() {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("source.cbz");
        let output_path = directory.path().join("converted.cbz");
        create_cbz(&source_path).unwrap();
        let mut archive = ImageArchive::process_with_web_cache(&source_path, false)
            .await
            .unwrap();
        let mut draft = archive.manifest.clone();
        {
            let mut editor = ComicEditor::new(&mut archive, &mut draft);
            assert_eq!(
                editor.add_local_page(&png_image()).await.unwrap(),
                "page-0001.png"
            );
            editor.manifest_mut().pages[0].title = "Cover".to_owned();
            editor.save().await.unwrap();
        }

        convert_to_cbz(&mut archive, &output_path).await.unwrap();
        let converted = ImageArchive::process_with_web_cache(&output_path, false)
            .await
            .unwrap();

        assert_eq!(converted.list_images(), vec!["0001.png"]);
        assert_eq!(converted.manifest.pages[0].filename, "0001.png");
        assert_eq!(converted.manifest.pages[0].title, "Cover");
    }

    #[tokio::test]
    async fn shared_editor_preserves_remote_pages_when_synchronizing() {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("source.cbz");
        create_cbz(&source_path).unwrap();
        let mut archive = ImageArchive::process_with_web_cache(&source_path, false)
            .await
            .unwrap();
        let mut draft = archive.manifest.clone();
        let remote_source = "https://example.org/page.png".to_owned();
        draft.pages.push(PageMetadata {
            filename: remote_source.clone(),
            title: "Remote page".to_owned(),
            ..PageMetadata::default()
        });

        let mut editor = ComicEditor::new(&mut archive, &mut draft);

        assert_eq!(editor.manifest_mut().pages.len(), 1);
        assert_eq!(editor.manifest_mut().pages[0].filename, remote_source);
        assert_eq!(editor.manifest_mut().pages[0].title, "Remote page");
    }
}
