use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{self, Read, Seek, SeekFrom};
use std::ptr;
use std::sync::Mutex;

use comic_archive::{decode_thumbnail_image, is_supported_format, model::Manifest};
use image::RgbaImage;
use sevenz_rust2::{ArchiveReader, EntryDecision, Password};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_POINTER, S_FALSE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_ARGB,
};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, implement};

const CLSID: GUID = GUID::from_u128(0x9b7a44d3_1271_4fa2_a644_a8e1cd8d7417);
const MAX_PAGE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_THUMBNAIL_SIZE: u32 = 4096;
const MAX_7Z_MEMORY_KIB: usize = 256 * 1024;
const MAX_7Z_DECODED_BYTES: u64 = 512 * 1024 * 1024;
const SEVEN_ZIP_SIGNATURE: [u8; 6] = [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c];

fn failure(message: impl std::fmt::Display) -> windows::core::Error {
    windows::core::Error::new(E_FAIL, message.to_string())
}

struct StreamReader(IStream);

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        let count = buf.len().min(u32::MAX as usize) as u32;
        unsafe { self.0.Read(buf.as_mut_ptr().cast(), count, Some(&mut read)) }
            .ok()
            .map_err(io::Error::other)?;
        Ok(read as usize)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let (offset, origin) = match from {
            SeekFrom::Start(offset) => (
                i64::try_from(offset).map_err(io::Error::other)?,
                STREAM_SEEK_SET,
            ),
            SeekFrom::Current(offset) => (offset, STREAM_SEEK_CUR),
            SeekFrom::End(offset) => (offset, STREAM_SEEK_END),
        };
        let mut position = 0;
        unsafe { self.0.Seek(offset, origin, Some(&mut position)) }.map_err(io::Error::other)?;
        Ok(position)
    }
}

fn thumbnail(mut reader: impl Read + Seek, size: u32) -> windows::core::Result<RgbaImage> {
    if size == 0 || size > MAX_THUMBNAIL_SIZE {
        return Err(E_INVALIDARG.into());
    }
    let mut signature = [0; 6];
    reader.read_exact(&mut signature).map_err(failure)?;
    reader.seek(SeekFrom::Start(0)).map_err(failure)?;
    let bytes = if signature == SEVEN_ZIP_SIGNATURE {
        seven_zip_page(reader)?
    } else {
        zip_page(reader)?
    };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let image = decode_thumbnail_image(&bytes, Some(limits)).map_err(failure)?;
    Ok(image.thumbnail(size, size).to_rgba8())
}

fn order_pages(
    mut pages: Vec<String>,
    manifest: Option<&str>,
) -> windows::core::Result<Vec<String>> {
    pages.sort();
    if let Some(text) = manifest {
        let mut manifest = Manifest::upgrade_to_current(text).map_err(failure)?;
        manifest.migrate_legacy_external_pages();
        pages = manifest.order_filenames(pages);
    }
    Ok(pages)
}

fn is_page(name: &str) -> bool {
    !name.split(['/', '\\']).any(|part| part.starts_with("._"))
        && is_supported_format!(&name.to_lowercase())
}

fn zip_page(reader: impl Read + Seek) -> windows::core::Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(reader).map_err(failure)?;
    let mut pages = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(failure)?;
        let name = entry.name().map_err(failure)?;
        if !entry.is_dir() && is_page(&name) {
            pages.push(name.into_owned());
        }
    }
    let manifest = match archive.by_name("manifest.toml") {
        Ok(entry) => {
            if entry.size() > MAX_MANIFEST_BYTES {
                return Err(failure("Manifest exceeds the thumbnail size limit"));
            }
            let mut text = String::new();
            entry
                .take(MAX_MANIFEST_BYTES + 1)
                .read_to_string(&mut text)
                .map_err(failure)?;
            if text.len() as u64 > MAX_MANIFEST_BYTES {
                return Err(failure("Manifest exceeds the thumbnail size limit"));
            }
            Some(text)
        }
        Err(zip::result::ZipError::FileNotFound) => None,
        Err(error) => return Err(failure(error)),
    };
    let pages = order_pages(pages, manifest.as_deref())?;
    let page = pages
        .first()
        .ok_or_else(|| failure("No image pages in archive"))?;
    let entry = archive.by_name(page).map_err(failure)?;
    if entry.size() > MAX_PAGE_BYTES {
        return Err(failure("Page exceeds the thumbnail size limit"));
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(failure)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(failure("Page exceeds the thumbnail size limit"));
    }
    Ok(bytes)
}

fn seven_zip_page(reader: impl Read + Seek) -> windows::core::Result<Vec<u8>> {
    let mut archive =
        ArchiveReader::new_with_memory_limit(reader, Password::empty(), MAX_7Z_MEMORY_KIB)
            .map_err(failure)?;
    archive.set_thread_count(1);
    let files = &archive.archive().files;
    let pages = files
        .iter()
        .filter(|entry| !entry.is_directory && !entry.is_anti_item && is_page(&entry.name))
        .map(|entry| entry.name.clone())
        .collect();
    let has_manifest = files
        .iter()
        .any(|entry| !entry.is_directory && entry.name == "manifest.toml");
    let manifest = if has_manifest {
        let bytes = seven_zip_entry(&mut archive, "manifest.toml", MAX_MANIFEST_BYTES)?;
        Some(String::from_utf8(bytes).map_err(failure)?)
    } else {
        None
    };
    let pages = order_pages(pages, manifest.as_deref())?;
    let page = pages
        .first()
        .ok_or_else(|| failure("No image pages in archive"))?;
    seven_zip_entry(&mut archive, page, MAX_PAGE_BYTES)
}

fn seven_zip_entry<R: Read + Seek>(
    archive: &mut ArchiveReader<R>,
    name: &str,
    max_bytes: u64,
) -> windows::core::Result<Vec<u8>> {
    seven_zip_entry_with_limit(archive, name, max_bytes, MAX_7Z_DECODED_BYTES)
}

fn seven_zip_entry_with_limit<R: Read + Seek>(
    archive: &mut ArchiveReader<R>,
    name: &str,
    max_bytes: u64,
    max_decoded_bytes: u64,
) -> windows::core::Result<Vec<u8>> {
    let entry = archive
        .archive()
        .files
        .iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| failure("Archive entry not found"))?;
    if entry.size > max_bytes {
        return Err(failure("Archive entry exceeds the thumbnail size limit"));
    }
    let target_index = archive
        .archive()
        .files
        .iter()
        .position(|entry| entry.name == name)
        .ok_or_else(|| failure("Archive entry not found"))?;
    let target_block = archive.archive().stream_map.file_block_index[target_index];
    let mut blocks_by_name = HashMap::new();
    for (entry, block) in archive
        .archive()
        .files
        .iter()
        .zip(&archive.archive().stream_map.file_block_index)
    {
        blocks_by_name
            .entry(entry.name.clone())
            .and_modify(|block| *block = None)
            .or_insert(Some(*block));
    }
    let mut result = None;
    let mut decoded = 0u64;
    archive
        .for_each_entries_with_decision(|entry, input| {
            if result.is_some() {
                return Ok(EntryDecision::Stop);
            }
            if let Some(Some(Some(block))) = blocks_by_name.get(&entry.name)
                && target_block.is_some_and(|target| target != *block)
            {
                return Ok(EntryDecision::SkipBlock);
            }
            if entry.name == name {
                let mut bytes = Vec::new();
                input.take(max_bytes + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > max_bytes {
                    return Err(sevenz_rust2::Error::Other(
                        "Archive entry exceeds the thumbnail size limit".into(),
                    ));
                }
                result = Some(bytes);
                return Ok(EntryDecision::Continue);
            }
            let remaining = max_decoded_bytes.saturating_sub(decoded);
            if entry.size > remaining {
                return Err(sevenz_rust2::Error::Other(
                    "7z archive exceeds the thumbnail decode limit".into(),
                ));
            }
            let count = io::copy(&mut input.take(remaining + 1), &mut io::sink())?;
            decoded += count;
            if decoded > max_decoded_bytes {
                return Err(sevenz_rust2::Error::Other(
                    "7z archive exceeds the thumbnail decode limit".into(),
                ));
            }
            Ok(EntryDecision::Continue)
        })
        .map_err(failure)?;
    result.ok_or_else(|| failure("Archive entry not found"))
}

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Provider {
    stream: Mutex<Option<IStream>>,
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _mode: u32) -> windows::core::Result<()> {
        let stream = stream.as_ref().ok_or(E_POINTER)?;
        let mut current = self.stream.lock().map_err(failure)?;
        if current.is_some() {
            return Err(failure("Thumbnail provider already initialized"));
        }
        *current = Some(stream.clone());
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(
        &self,
        size: u32,
        bitmap: *mut HBITMAP,
        alpha: *mut WTS_ALPHATYPE,
    ) -> windows::core::Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *bitmap = HBITMAP::default();
        }
        let guard = self.stream.lock().map_err(failure)?;
        let stream = guard
            .as_ref()
            .ok_or_else(|| failure("Thumbnail provider not initialized"))?;
        let image = thumbnail(StreamReader(stream.clone()), size)?;
        let (width, height) = image.dimensions();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        let handle = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), image.len()) };
        for (src, dst) in image
            .as_raw()
            .chunks_exact(4)
            .zip(pixels.chunks_exact_mut(4))
        {
            let a = u16::from(src[3]);
            dst[0] = ((u16::from(src[2]) * a + 127) / 255) as u8;
            dst[1] = ((u16::from(src[1]) * a + 127) / 255) as u8;
            dst[2] = ((u16::from(src[0]) * a + 127) / 255) as u8;
            dst[3] = src[3];
        }
        unsafe {
            *bitmap = handle;
            *alpha = WTSAT_ARGB;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        result: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if result.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *result = ptr::null_mut();
        }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IThumbnailProvider = Provider {
            stream: Mutex::new(None),
        }
        .into();
        unsafe { provider.query(iid, result).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    result: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || result.is_null() {
        return E_POINTER;
    }
    unsafe {
        *result = ptr::null_mut();
    }
    if unsafe { *clsid } != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    unsafe { factory.query(iid, result) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Keep the DLL loaded for the lifetime of the hosting process.
    S_FALSE
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgba};
    use std::io::{Cursor, Write};
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW, HGDIOBJ};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use zip::write::SimpleFileOptions;

    fn png(color: [u8; 4]) -> Vec<u8> {
        let image = RgbaImage::from_pixel(20, 10, Rgba(color));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn comic(manifest: Option<&str>) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, color) in [
            ("002.png", [0, 0, 255, 255]),
            ("._ignored.png", [0, 255, 0, 255]),
            ("001.png", [255, 0, 0, 255]),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&png(color)).unwrap();
        }
        if let Some(manifest) = manifest {
            zip.start_file("manifest.toml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(manifest.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn comic_7z(manifest: Option<&str>) -> Vec<u8> {
        let mut archive = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        for (name, color) in [
            ("002.PNG", [0, 0, 255, 255]),
            ("._ignored.png", [0, 255, 0, 255]),
            ("001.png", [255, 0, 0, 255]),
        ] {
            archive
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file(name),
                    Some(Cursor::new(png(color))),
                )
                .unwrap();
        }
        if let Some(manifest) = manifest {
            archive
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("manifest.toml"),
                    Some(Cursor::new(manifest.as_bytes())),
                )
                .unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn chooses_first_page_and_respects_manifest_order() {
        let image = thumbnail(Cursor::new(comic(None)), 8).unwrap();
        assert_eq!(image.dimensions(), (8, 4));
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);

        let manifest =
            "version = 2\n[meta]\ntitle = 'Test'\nauthor = 'Test'\n[[pages]]\nsource = '002.png'\n";
        let image = thumbnail(Cursor::new(comic(Some(manifest))), 8).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn rejects_invalid_archive_manifest_and_size() {
        assert!(thumbnail(Cursor::new(b"not a zip"), 100).is_err());
        assert!(thumbnail(Cursor::new(comic(Some("invalid manifest"))), 100).is_err());
        assert!(thumbnail(Cursor::new(comic(None)), 0).is_err());
        assert!(thumbnail(Cursor::new(comic(None)), MAX_THUMBNAIL_SIZE + 1).is_err());
    }

    #[test]
    fn seven_zip_uses_page_order_and_rejects_invalid_manifest() {
        let image = thumbnail(Cursor::new(comic_7z(None)), 8).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);
        let manifest =
            "version = 2\n[meta]\ntitle = 'Test'\nauthor = 'Test'\n[[pages]]\nsource = '002.PNG'\n";
        let image = thumbnail(Cursor::new(comic_7z(Some(manifest))), 8).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert!(thumbnail(Cursor::new(comic_7z(Some("invalid manifest"))), 8).is_err());
    }

    #[test]
    fn seven_zip_rejects_oversized_entries() {
        let mut archive =
            ArchiveReader::new(Cursor::new(comic_7z(None)), Password::empty()).unwrap();
        assert!(seven_zip_entry(&mut archive, "001.png", 1).is_err());
    }

    #[test]
    fn reads_solid_seven_zip_with_manifest_after_pages() {
        let manifest = b"version = 2\n[meta]\ntitle = 'Test'\nauthor = 'Test'\n[[pages]]\nsource = '002.png'\n";
        let entries = [
            ("001.png", png([255, 0, 0, 255])),
            ("002.png", png([0, 0, 255, 255])),
            ("manifest.toml", manifest.to_vec()),
        ];
        let mut archive = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        archive
            .push_archive_entries(
                entries
                    .iter()
                    .map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(*name))
                    .collect(),
                entries
                    .into_iter()
                    .map(|(_, bytes)| Cursor::new(bytes).into())
                    .collect(),
            )
            .unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let image = thumbnail(Cursor::new(bytes), 8).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn skips_unrelated_blocks_and_limits_solid_decode() {
        let entries = [
            ("large.bin", vec![0; 128]),
            ("001.png", png([255, 0, 0, 255])),
        ];
        let mut archive = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        for (name, bytes) in &entries {
            archive
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file(*name),
                    Some(Cursor::new(bytes)),
                )
                .unwrap();
        }
        let bytes = archive.finish().unwrap().into_inner();
        let mut reader = ArchiveReader::new(Cursor::new(bytes), Password::empty()).unwrap();
        assert!(seven_zip_entry_with_limit(&mut reader, "001.png", MAX_PAGE_BYTES, 1).is_ok());

        let mut archive = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        archive
            .push_archive_entries(
                entries
                    .iter()
                    .map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(*name))
                    .collect(),
                entries
                    .into_iter()
                    .map(|(_, bytes)| Cursor::new(bytes).into())
                    .collect(),
            )
            .unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let mut reader = ArchiveReader::new(Cursor::new(bytes), Password::empty()).unwrap();
        assert!(seven_zip_entry_with_limit(&mut reader, "001.png", MAX_PAGE_BYTES, 1).is_err());
    }

    #[test]
    #[ignore = "set COMIC_TEST_CB7 to a local CB7 archive to run this test"]
    fn reads_local_cb7() {
        let path = std::env::var_os("COMIC_TEST_CB7").expect("COMIC_TEST_CB7 must be set");
        let file = std::fs::File::open(path).unwrap();
        let image = thumbnail(file, 256).unwrap();
        assert!(image.width() > 0 && image.height() > 0);
    }

    #[test]
    fn com_factory_initializes_stream_and_returns_a_bitmap() {
        for bytes in [comic(None), comic_7z(None)] {
            assert_com_thumbnail(&bytes);
        }
    }

    fn assert_com_thumbnail(bytes: &[u8]) {
        let mut raw = ptr::null_mut();
        unsafe {
            DllGetClassObject(&CLSID, &IClassFactory::IID, &mut raw)
                .ok()
                .unwrap();
        }
        let factory = unsafe { IClassFactory::from_raw(raw) };
        let provider: IThumbnailProvider = unsafe { factory.CreateInstance(None) }.unwrap();
        let initialize: IInitializeWithStream = provider.cast().unwrap();
        let stream = unsafe { SHCreateMemStream(Some(bytes)) }.unwrap();
        unsafe { initialize.Initialize(&stream, 0) }.unwrap();
        assert!(unsafe { initialize.Initialize(&stream, 0) }.is_err());
        let mut bitmap = HBITMAP::default();
        let mut alpha = WTS_ALPHATYPE::default();
        unsafe { provider.GetThumbnail(8, &mut bitmap, &mut alpha) }.unwrap();
        assert_eq!(alpha, WTSAT_ARGB);
        let mut info = BITMAP::default();
        let object = HGDIOBJ(bitmap.0);
        let written = unsafe {
            GetObjectW(
                object,
                std::mem::size_of::<BITMAP>() as i32,
                Some((&mut info as *mut BITMAP).cast()),
            )
        };
        assert_eq!(written as usize, std::mem::size_of::<BITMAP>());
        assert_eq!((info.bmWidth, info.bmHeight), (8, 4));
        assert_eq!(
            unsafe { std::slice::from_raw_parts(info.bmBits.cast::<u8>(), 4) },
            &[0, 0, 255, 255]
        );
        assert!(unsafe { DeleteObject(object) }.as_bool());
    }
}
