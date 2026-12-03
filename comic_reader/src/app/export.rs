//! Exports loaded pages or a complete comic archive.

use super::ComicExportProgress;
use crate::modes::CustomSpreadLayout;
use crate::prelude::*;

#[derive(Clone)]
pub(super) struct SpreadExportSettings {
    pub(super) dual_page_mode: bool,
    pub(super) spread_mode: SpreadMode,
    pub(super) right_to_left: bool,
    pub(super) aligned_spreads: CustomSpreadLayout,
    pub(super) custom_spreads: CustomSpreadLayout,
}

pub(super) fn prepare_page_export(
    filename: &str,
    first: Vec<u8>,
    second: Option<&[u8]>,
    force_pair: bool,
    first_on_left: bool,
    adjustments: crate::config::ImageAdjustments,
) -> Result<(String, Vec<u8>), String> {
    let basename = std::path::Path::new(filename)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(filename);
    let stem = std::path::Path::new(basename)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or(basename);
    if let Some(second) = second
        && let Some(spread) =
            compose_pair_with_adjustments(&first, second, force_pair, first_on_left, adjustments)?
    {
        return Ok((format!("{stem}-spread.png"), spread));
    }
    if let Some(adjusted) = adjusted_page_png(&first, adjustments)? {
        return Ok((format!("{stem}.png"), adjusted));
    }
    Ok((basename.to_owned(), first))
}

pub(super) fn compose_pair_if_applicable(
    first_bytes: &[u8],
    second_bytes: &[u8],
    force_pair: bool,
    first_on_left: bool,
) -> Result<Option<Vec<u8>>, String> {
    compose_pair_with_adjustments(
        first_bytes,
        second_bytes,
        force_pair,
        first_on_left,
        crate::config::ImageAdjustments::default(),
    )
}

pub(super) fn compose_pair_with_adjustments(
    first_bytes: &[u8],
    second_bytes: &[u8],
    force_pair: bool,
    first_on_left: bool,
    adjustments: crate::config::ImageAdjustments,
) -> Result<Option<Vec<u8>>, String> {
    if is_gif(first_bytes) || is_gif(second_bytes) {
        return Ok(None);
    }

    let mut first = match image::load_from_memory(first_bytes) {
        Ok(image) => image,
        Err(_) if !force_pair => return Ok(None),
        Err(error) => return Err(format!("Could not decode first stitched page: {error}")),
    };
    let mut second = match image::load_from_memory(second_bytes) {
        Ok(image) => image,
        Err(_) if !force_pair => return Ok(None),
        Err(error) => return Err(format!("Could not decode second stitched page: {error}")),
    };

    if !force_pair && first.dimensions() != second.dimensions() {
        return Ok(None);
    }

    if adjustments != crate::config::ImageAdjustments::default() {
        adjust_decoded_image(&mut first, first_bytes, adjustments)?;
        adjust_decoded_image(&mut second, second_bytes, adjustments)?;
    }
    let stitched = compose_spread_images(&first, &second, first_on_left);
    let mut encoded = std::io::Cursor::new(Vec::new());
    stitched
        .write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|error| format!("Could not encode stitched pages: {error}"))?;
    Ok(Some(encoded.into_inner()))
}

pub(super) fn adjusted_page_png(
    data: &[u8],
    adjustments: crate::config::ImageAdjustments,
) -> Result<Option<Vec<u8>>, String> {
    if adjustments == crate::config::ImageAdjustments::default()
        || crate::image_adjustments::excludes_adjustments(data)
            .map_err(|error| format!("Could not inspect image: {error}"))?
    {
        return Ok(None);
    }
    let mut image = image::load_from_memory(data)
        .map_err(|error| format!("Could not decode image for adjustment: {error}"))?;
    adjust_decoded_image(&mut image, data, adjustments)?;
    let mut encoded = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|error| format!("Could not encode adjusted image: {error}"))?;
    Ok(Some(encoded.into_inner()))
}

fn adjust_decoded_image(
    image: &mut image::DynamicImage,
    data: &[u8],
    adjustments: crate::config::ImageAdjustments,
) -> Result<(), String> {
    if !crate::image_adjustments::excludes_adjustments(data)
        .map_err(|error| format!("Could not inspect image: {error}"))?
    {
        let mut pixels = image.to_rgba8();
        crate::image_adjustments::apply(&mut pixels, adjustments);
        *image = image::DynamicImage::ImageRgba8(pixels);
    }
    Ok(())
}

fn compose_spread_images(
    first: &image::DynamicImage,
    second: &image::DynamicImage,
    first_on_left: bool,
) -> image::DynamicImage {
    let (first_width, first_height) = first.dimensions();
    let (second_width, second_height) = second.dimensions();
    let mut canvas = image::RgbaImage::new(
        first_width.saturating_add(second_width),
        first_height.max(second_height),
    );
    let first_x = if first_on_left { 0 } else { second_width };
    let second_x = if first_on_left { first_width } else { 0 };
    let first_y = (canvas.height() - first_height) / 2;
    let second_y = (canvas.height() - second_height) / 2;

    image::imageops::overlay(
        &mut canvas,
        &first.to_rgba8(),
        i64::from(first_x),
        i64::from(first_y),
    );
    image::imageops::overlay(
        &mut canvas,
        &second.to_rgba8(),
        i64::from(second_x),
        i64::from(second_y),
    );

    image::DynamicImage::ImageRgba8(canvas)
}

pub(super) fn export_comic_as_cbz(
    archive: &Arc<Mutex<ImageArchive>>,
    filenames: &[String],
    spread_settings: &SpreadExportSettings,
    output_path: &std::path::Path,
    progress: &Mutex<ComicExportProgress>,
    has_remote_pages: bool,
    ctx: &Context,
) -> Result<(), String> {
    use std::{io::Write, path::Path};
    use zip::{ZipWriter, write::SimpleFileOptions as FileOptions};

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

        let mut source_index = 0;
        let mut output_index = 0;
        let mut pending_image: Option<(usize, String, Vec<u8>, u64)> = None;
        let mut exported_pages = Vec::new();

        while source_index < filenames.len() {
            if let Ok(mut progress) = progress.lock() {
                progress.current_page = Some(source_index + 1);
            } else {
                return Err("Comic export progress state was poisoned".to_string());
            }
            ctx.request_repaint();

            let (page_index, filename, image, mut network_bytes) =
                if let Some(pending) = pending_image.take() {
                    pending
                } else {
                    read_export_page(archive, filenames, source_index)?
                };
            if page_index != source_index {
                return Err("Comic export page order became inconsistent".to_string());
            }

            let pair_candidate = spread_settings.dual_page_mode
                && source_index + 1 < filenames.len()
                && match spread_settings.spread_mode {
                    SpreadMode::Aligned => {
                        spread_settings.aligned_spreads.has_pair_start(source_index)
                    }
                    SpreadMode::Custom => {
                        spread_settings.custom_spreads.has_pair_start(source_index)
                    }
                };
            let mut paired_filename = None;
            let mut output_image = image.clone();
            let mut output_extension =
                image_extension(&filename, &image).unwrap_or_else(|| "img".to_string());

            if pair_candidate {
                let second = read_export_page(archive, filenames, source_index + 1)?;
                network_bytes = second.3;
                let force_pair = spread_settings.spread_mode == SpreadMode::Custom;
                if let Some(stitched) = compose_pair_if_applicable(
                    &image,
                    &second.2,
                    force_pair,
                    !spread_settings.right_to_left,
                )? {
                    output_image = stitched;
                    output_extension = "png".to_string();
                    paired_filename = Some(second.1);
                } else {
                    pending_image = Some(second);
                }
            }

            let entry_name = format!("{:04}.{output_extension}", output_index + 1);
            zip.start_file(&entry_name, options)
                .map_err(|error| error.to_string())?;
            if let Some(second_filename) = paired_filename {
                zip.write_all(&output_image)
                    .map_err(|error| error.to_string())?;
                exported_pages.push(merged_page_metadata(
                    &manifest,
                    &filename,
                    &second_filename,
                    &entry_name,
                ));
                source_index += 2;
            } else {
                zip.write_all(&image).map_err(|error| error.to_string())?;
                exported_pages.push(single_page_metadata(&manifest, &filename, &entry_name));
                source_index += 1;
            };

            output_index += 1;
            let mut progress = progress
                .lock()
                .map_err(|_| "Comic export progress state was poisoned".to_string())?;
            progress.completed_pages = source_index;
            progress.current_page = None;
            if has_remote_pages {
                progress.network_bytes = network_bytes.saturating_sub(initial_network_bytes);
            }
            ctx.request_repaint();
        }

        manifest.pages = exported_pages;
        manifest.stitches.clear();
        let mut reading = manifest.reading.unwrap_or_default();
        reading.dual_page_mode = false;
        reading.spread_mode = SpreadMode::Aligned;
        manifest.reading = Some(reading);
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

fn is_gif(data: &[u8]) -> bool {
    image::guess_format(data).is_ok_and(|format| format == image::ImageFormat::Gif)
}

fn read_export_page(
    archive: &Arc<Mutex<ImageArchive>>,
    filenames: &[String],
    index: usize,
) -> Result<(usize, String, Vec<u8>, u64), String> {
    let filename = filenames
        .get(index)
        .ok_or_else(|| format!("Page index {index} is out of bounds"))?
        .clone();
    let mut archive = archive
        .lock()
        .map_err(|_| "Comic archive lock was poisoned".to_string())?;
    let image = archive
        .backend
        .read_image_by_name_sync(&filename)
        .map_err(|error| format!("Failed to read page {filename}: {error}"))?;
    let network_bytes = archive.backend.network_bytes_downloaded();
    Ok((index, filename, image, network_bytes))
}

#[cfg(test)]
mod tests {
    use super::{
        adjusted_page_png, compose_pair_if_applicable, compose_pair_with_adjustments,
        compose_spread_images, prepare_page_export,
    };
    use crate::config::ImageAdjustments;
    use image::{DynamicImage, GenericImageView, ImageBuffer, ImageFormat, Rgba};
    use std::io::Cursor;

    fn png_bytes(color: Rgba<u8>) -> Vec<u8> {
        let image = ImageBuffer::from_pixel(1, 1, color);
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn spread_composition_places_pages_in_reading_order() {
        let first = DynamicImage::ImageRgba8(ImageBuffer::from_pixel(1, 1, Rgba([255, 0, 0, 255])));
        let second =
            DynamicImage::ImageRgba8(ImageBuffer::from_pixel(1, 1, Rgba([0, 0, 255, 255])));

        let spread = compose_spread_images(&first, &second, false);

        assert_eq!(spread.dimensions(), (2, 1));
        assert_eq!(spread.get_pixel(0, 0), Rgba([0, 0, 255, 255]));
        assert_eq!(spread.get_pixel(1, 0), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn gif_pages_are_never_composed_even_when_forced() {
        let gif = b"GIF89a";
        let page = png_bytes(Rgba([255, 0, 0, 255]));

        assert_eq!(
            compose_pair_if_applicable(gif, &page, true, true).unwrap(),
            None
        );
    }

    #[test]
    fn adjusted_single_page_matches_reader_pixels_and_preserves_alpha() {
        let source = png_bytes(Rgba([40, 80, 120, 128]));
        let settings = ImageAdjustments {
            brightness: 25,
            invert: true,
            ..ImageAdjustments::default()
        };
        let mut displayed = image::load_from_memory(&source).unwrap().to_rgba8();
        crate::image_adjustments::apply(&mut displayed, settings);
        let output = adjusted_page_png(&source, settings).unwrap().unwrap();
        assert_eq!(image::guess_format(&output).unwrap(), ImageFormat::Png);
        assert_eq!(
            image::load_from_memory(&output).unwrap().to_rgba8(),
            displayed
        );
        assert_eq!(displayed.get_pixel(0, 0)[3], 128);
        assert_eq!(
            adjusted_page_png(&source, ImageAdjustments::default()).unwrap(),
            None
        );
    }

    #[test]
    fn prepared_page_export_saves_adjusted_png_and_keeps_original_when_disabled() {
        let source = png_bytes(Rgba([40, 80, 120, 255]));
        let settings = ImageAdjustments {
            invert: true,
            ..ImageAdjustments::default()
        };
        let (name, output) = prepare_page_export(
            "folder/page.jpg",
            source.clone(),
            None,
            false,
            true,
            settings,
        )
        .unwrap();
        assert_eq!(name, "page.png");
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(name);
        std::fs::write(&path, output).unwrap();
        assert_eq!(
            image::open(path).unwrap().get_pixel(0, 0),
            Rgba([215, 175, 135, 255])
        );
        let (name, output) = prepare_page_export(
            "folder/page.jpg",
            source.clone(),
            None,
            false,
            true,
            ImageAdjustments::default(),
        )
        .unwrap();
        assert_eq!(name, "page.jpg");
        assert_eq!(output, source);
    }

    #[test]
    fn adjusted_spreads_apply_correction_to_each_page_before_composition() {
        let page = |values: [u8; 2]| {
            let image = ImageBuffer::from_fn(2, 1, |x, _| {
                let value = values[x as usize];
                Rgba([value, value, value, 255])
            });
            let mut bytes = Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(image)
                .write_to(&mut bytes, ImageFormat::Png)
                .unwrap();
            bytes.into_inner()
        };
        let first = page([30, 80]);
        let second = page([130, 180]);
        let settings = ImageAdjustments {
            auto_color: true,
            ..ImageAdjustments::default()
        };
        let result = compose_pair_with_adjustments(&first, &second, true, false, settings)
            .unwrap()
            .unwrap();
        let spread = image::load_from_memory(&result).unwrap().to_rgba8();
        assert_eq!(spread.dimensions(), (4, 1));
        assert_eq!(*spread.get_pixel(0, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*spread.get_pixel(1, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*spread.get_pixel(2, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*spread.get_pixel(3, 0), Rgba([255, 255, 255, 255]));
        let (name, output) =
            prepare_page_export("first.jpg", first, Some(&second), true, false, settings).unwrap();
        assert_eq!(name, "first-spread.png");
        assert_eq!(image::load_from_memory(&output).unwrap().to_rgba8(), spread);
    }

    #[test]
    fn gif_and_animated_png_are_not_adjusted_and_errors_are_reported() {
        let settings = ImageAdjustments {
            invert: true,
            ..ImageAdjustments::default()
        };
        let mut gif = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(1, 1)
            .write_to(&mut gif, ImageFormat::Gif)
            .unwrap();
        assert_eq!(adjusted_page_png(gif.get_ref(), settings).unwrap(), None);
        let (name, output) = prepare_page_export(
            "page.gif",
            gif.get_ref().clone(),
            None,
            false,
            true,
            settings,
        )
        .unwrap();
        assert_eq!(name, "page.gif");
        assert_eq!(output, *gif.get_ref());
        let mut png = png_bytes(Rgba([1, 2, 3, 255]));
        png.splice(
            33..33,
            [
                0, 0, 0, 8, 97, 99, 84, 76, 0, 0, 0, 2, 0, 0, 0, 0, 243, 141, 147, 112,
            ],
        );
        assert_eq!(adjusted_page_png(&png, settings).unwrap(), None);
        assert!(adjusted_page_png(b"invalid image", settings).is_err());
    }

    #[cfg(feature = "webp_animation")]
    #[test]
    fn animated_webp_is_not_adjusted() {
        let mut encoder = webp_animation::Encoder::new((2, 2)).unwrap();
        encoder.add_frame(&[10, 20, 30, 255].repeat(4), 0).unwrap();
        encoder
            .add_frame(&[40, 50, 60, 255].repeat(4), 100)
            .unwrap();
        let bytes = encoder.finalize(200).unwrap();
        let settings = ImageAdjustments {
            invert: true,
            ..ImageAdjustments::default()
        };
        assert_eq!(adjusted_page_png(&bytes, settings).unwrap(), None);
    }
}

fn image_extension(filename: &str, data: &[u8]) -> Option<String> {
    filename
        .split(['?', '#'])
        .next()
        .and_then(|name| std::path::Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            !extension.is_empty() && extension.chars().all(|ch| ch.is_ascii_alphanumeric())
        })
        .map(str::to_ascii_lowercase)
        .or_else(|| {
            image::guess_format(data)
                .ok()
                .and_then(|format| format.extensions_str().first().map(|ext| ext.to_string()))
        })
}

fn single_page_metadata(manifest: &Manifest, source: &str, output: &str) -> PageMetadata {
    let mut page = manifest
        .pages
        .iter()
        .find(|page| page.filename == source)
        .cloned()
        .unwrap_or_default();
    page.filename = output.to_string();
    page
}

fn merged_page_metadata(
    manifest: &Manifest,
    first_source: &str,
    second_source: &str,
    output: &str,
) -> PageMetadata {
    let mut first = single_page_metadata(manifest, first_source, output);
    let second = manifest
        .pages
        .iter()
        .find(|page| page.filename == second_source);
    if let Some(second) = second {
        if first.title.is_empty() {
            first.title = second.title.clone();
        } else if !second.title.is_empty() {
            first.title = format!("{} / {}", first.title, second.title);
        }
        if !second.note.is_empty() {
            if first.note.is_empty() {
                first.note = second.note.clone();
            } else {
                first.note = format!("{}\n\n{}", first.note, second.note);
            }
        }
        for tag in &second.tags {
            if !first.tags.contains(tag) {
                first.tags.push(tag.clone());
            }
        }
    }
    first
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
