//! Exports loaded pages or a complete comic archive.

use super::ComicExportProgress;
use crate::prelude::*;

pub(super) fn export_comic_as_cbz(
    archive: &Arc<Mutex<ImageArchive>>,
    filenames: &[String],
    output_path: &std::path::Path,
    progress: &Mutex<ComicExportProgress>,
    is_web_archive: bool,
    ctx: &Context,
) -> Result<(), String> {
    use std::{io::Write, path::Path};
    use zip::{ZipWriter, write::FileOptions};

    if filenames.is_empty() {
        return Err("No pages are available to export".to_string());
    }

    let parent = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp_file =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    let (initial_network_bytes, mut manifest) = {
        let archive = archive
            .lock()
            .map_err(|_| "Comic archive lock was poisoned".to_string())?;
        (
            archive.backend.network_bytes_downloaded(),
            archive.manifest.clone(),
        )
    };
    {
        let mut zip = ZipWriter::new(temp_file.as_file_mut());
        let options = FileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .unix_permissions(0o644);

        for (index, filename) in filenames.iter().enumerate() {
            if let Ok(mut progress) = progress.lock() {
                progress.current_page = Some(index + 1);
            } else {
                return Err("Comic export progress state was poisoned".to_string());
            }
            ctx.request_repaint();

            let (image, network_bytes) = {
                let mut archive = archive
                    .lock()
                    .map_err(|_| "Comic archive lock was poisoned".to_string())?;
                let image = archive
                    .backend
                    .read_image_by_name_sync(filename)
                    .map_err(|error| format!("Failed to read page {filename}: {error}"))?;
                let network_bytes = archive.backend.network_bytes_downloaded();
                (image, network_bytes)
            };
            let extension = filename
                .split(['?', '#'])
                .next()
                .and_then(|name| std::path::Path::new(name).extension())
                .and_then(|extension| extension.to_str())
                .filter(|extension| {
                    !extension.is_empty() && extension.chars().all(|ch| ch.is_ascii_alphanumeric())
                })
                .map(str::to_ascii_lowercase)
                .or_else(|| {
                    image::guess_format(&image).ok().and_then(|format| {
                        format.extensions_str().first().map(|ext| ext.to_string())
                    })
                })
                .unwrap_or_else(|| "img".to_string());
            let entry_name = format!("{:04}.{extension}", index + 1);
            zip.start_file(entry_name, options)
                .map_err(|error| error.to_string())?;
            zip.write_all(&image).map_err(|error| error.to_string())?;
            let mut progress = progress
                .lock()
                .map_err(|_| "Comic export progress state was poisoned".to_string())?;
            progress.completed_pages = index + 1;
            progress.current_page = None;
            if is_web_archive {
                progress.network_bytes = network_bytes.saturating_sub(initial_network_bytes);
            }
            ctx.request_repaint();
        }

        manifest.meta.web_archive = false;
        manifest.external_pages = None;
        let manifest = toml::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
        zip.start_file("manifest.toml", options)
            .map_err(|error| error.to_string())?;
        zip.write_all(manifest.as_bytes())
            .map_err(|error| error.to_string())?;
        zip.finish().map_err(|error| error.to_string())?;
    }

    temp_file
        .persist(output_path)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

pub(super) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}
