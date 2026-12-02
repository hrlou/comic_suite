//! Persistent cache for generated comic cover thumbnails.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const CACHE_MAGIC: &[u8; 8] = b"CS-COVR1";

pub(crate) struct CachedThumbnail {
    pub(crate) bytes: Vec<u8>,
    pub(crate) warning: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct CacheStats {
    pub(crate) directory: PathBuf,
    pub(crate) files: usize,
    pub(crate) bytes: u64,
}

fn cache_directory() -> Result<PathBuf, String> {
    directories::ProjectDirs::from("com", "comic-suite", "Comic Suite")
        .map(|dirs| dirs.cache_dir().join("cover-thumbnails"))
        .ok_or_else(|| "Unable to determine the thumbnail cache directory".to_string())
}

pub(crate) fn clear() -> Result<(), String> {
    clear_directory(&cache_directory()?)
}

pub(crate) fn inspect() -> Result<CacheStats, String> {
    inspect_directory(&cache_directory()?)
}

fn inspect_directory(directory: &Path) -> Result<CacheStats, String> {
    let mut stats = CacheStats {
        directory: directory.to_owned(),
        files: 0,
        bytes: 0,
    };
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(stats),
        Err(error) => {
            return Err(format!(
                "Could not inspect {}: {error}",
                directory.display()
            ));
        }
    };
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("Could not inspect {}: {error}", directory.display()))?;
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Could not inspect {}: {error}", entry.path().display()))?;
        if metadata.is_file() {
            stats.files += 1;
            stats.bytes = stats.bytes.saturating_add(metadata.len());
        }
    }
    Ok(stats)
}

fn clear_directory(cache_dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(cache_dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not clear thumbnail cache at {}: {error}",
            cache_dir.display()
        )),
    }
}

pub(crate) fn load_or_generate(
    source: &Path,
    generate: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<CachedThumbnail, String> {
    let Some(cache_dir) = directories::ProjectDirs::from("com", "comic-suite", "Comic Suite")
        .map(|dirs| dirs.cache_dir().join("cover-thumbnails"))
    else {
        return Ok(CachedThumbnail {
            bytes: generate()?,
            warning: Some("Could not determine the thumbnail cache directory.".to_string()),
        });
    };

    load_or_generate_in(&cache_dir, source, generate)
}

fn load_or_generate_in(
    cache_dir: &Path,
    source: &Path,
    generate: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<CachedThumbnail, String> {
    let signature = match source_signature(source) {
        Ok(signature) => signature,
        Err(error) => {
            return Ok(CachedThumbnail {
                bytes: generate()?,
                warning: Some(format!(
                    "Could not inspect {} for thumbnail caching: {error}",
                    source.display()
                )),
            });
        }
    };
    let cache_path = cache_path(cache_dir, source);

    match read_cached(&cache_path, signature) {
        Ok(Some(bytes)) => {
            if image::load_from_memory(&bytes).is_ok() {
                return Ok(CachedThumbnail {
                    bytes,
                    warning: None,
                });
            }
        }
        Ok(None) => {}
        Err(error) => {
            return Ok(CachedThumbnail {
                bytes: generate()?,
                warning: Some(format!(
                    "Could not read cached thumbnail {}: {error}",
                    cache_path.display()
                )),
            });
        }
    }

    let bytes = generate()?;
    let warning = write_cached(cache_dir, &cache_path, signature, &bytes).err();
    Ok(CachedThumbnail { bytes, warning })
}

fn cache_path(cache_dir: &Path, source: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    cache_dir.join(format!("{:016x}.bin", hasher.finish()))
}

fn source_signature(source: &Path) -> Result<u64, String> {
    let metadata = std::fs::metadata(source)
        .map_err(|error| format!("Could not inspect {}: {error}", source.display()))?;
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    hash_metadata(&metadata, &mut hasher);

    if metadata.is_dir() {
        let mut children = std::fs::read_dir(source)
            .map_err(|error| format!("Could not inspect {}: {error}", source.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Could not read entries in {}: {error}", source.display()))?;
        children.sort_by_key(|entry| entry.file_name());

        for child in children {
            child.file_name().hash(&mut hasher);
            let metadata = child.metadata().map_err(|error| {
                format!("Could not inspect {}: {error}", child.path().display())
            })?;
            hash_metadata(&metadata, &mut hasher);
        }
    }

    Ok(hasher.finish())
}

fn hash_metadata(metadata: &std::fs::Metadata, hasher: &mut DefaultHasher) {
    metadata.is_dir().hash(hasher);
    metadata.len().hash(hasher);
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .hash(hasher);
}

fn read_cached(path: &Path, signature: u64) -> Result<Option<Vec<u8>>, String> {
    let contents = match std::fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };

    if contents.len() <= CACHE_MAGIC.len() + 8 || &contents[..CACHE_MAGIC.len()] != CACHE_MAGIC {
        return Ok(None);
    }
    let cached_signature = u64::from_le_bytes(
        contents[CACHE_MAGIC.len()..CACHE_MAGIC.len() + 8]
            .try_into()
            .expect("signature slice has a fixed length"),
    );
    if cached_signature != signature {
        return Ok(None);
    }

    Ok(Some(contents[CACHE_MAGIC.len() + 8..].to_vec()))
}

fn write_cached(
    cache_dir: &Path,
    cache_path: &Path,
    signature: u64,
    bytes: &[u8],
) -> Result<(), String> {
    std::fs::create_dir_all(cache_dir)
        .map_err(|error| format!("Could not create {}: {error}", cache_dir.display()))?;

    let mut temporary = tempfile::NamedTempFile::new_in(cache_dir)
        .map_err(|error| format!("Could not create a temporary cache file: {error}"))?;
    temporary
        .write_all(CACHE_MAGIC)
        .and_then(|()| temporary.write_all(&signature.to_le_bytes()))
        .and_then(|()| temporary.write_all(bytes))
        .map_err(|error| format!("Could not write cached thumbnail: {error}"))?;
    temporary
        .persist(cache_path)
        .map_err(|error| format!("Could not store {}: {}", cache_path.display(), error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{clear_directory, inspect_directory, load_or_generate_in, write_cached};
    use std::{cell::Cell, path::Path};

    #[test]
    fn generated_thumbnail_is_reused_and_invalidated_when_source_changes() {
        let directory = tempfile::tempdir().unwrap();
        let cache_dir = directory.path().join("cache");
        let comic = directory.path().join("comic.cbz");
        std::fs::write(&comic, b"source").unwrap();

        let calls = Cell::new(0);
        let first = load_or_generate_in(&cache_dir, &comic, || {
            calls.set(calls.get() + 1);
            Ok(image_bytes())
        })
        .unwrap();
        let second = load_or_generate_in(&cache_dir, &comic, || {
            calls.set(calls.get() + 1);
            Ok(image_bytes())
        })
        .unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(first.bytes, second.bytes);
        assert!(second.warning.is_none());

        std::fs::write(&comic, b"updated source").unwrap();
        let updated = load_or_generate_in(&cache_dir, &comic, || {
            calls.set(calls.get() + 1);
            Ok(image_bytes())
        })
        .unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(updated.bytes, image_bytes());
    }

    #[test]
    fn directory_thumbnail_cache_tracks_child_changes() {
        let directory = tempfile::tempdir().unwrap();
        let cache_dir = directory.path().join("cache");
        let comic_folder = directory.path().join("comic");
        std::fs::create_dir(&comic_folder).unwrap();
        let image = comic_folder.join("001.png");
        std::fs::write(&image, b"image").unwrap();

        let calls = Cell::new(0);
        let generate = || {
            calls.set(calls.get() + 1);
            Ok(image_bytes())
        };
        load_or_generate_in(&cache_dir, Path::new(&comic_folder), generate).unwrap();
        std::fs::write(&image, b"changed image").unwrap();
        load_or_generate_in(&cache_dir, Path::new(&comic_folder), || {
            calls.set(calls.get() + 1);
            Ok(image_bytes())
        })
        .unwrap();
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn clearing_cache_removes_only_the_thumbnail_cache_directory() {
        let directory = tempfile::tempdir().unwrap();
        let cache_dir = directory.path().join("cache");
        let source = directory.path().join("comic.cbz");
        std::fs::write(&source, b"source").unwrap();
        let signature = super::source_signature(&source).unwrap();
        let cache_path = super::cache_path(&cache_dir, &source);
        write_cached(&cache_dir, &cache_path, signature, &image_bytes()).unwrap();

        assert!(cache_path.is_file());
        clear_directory(&cache_dir).unwrap();
        assert!(!cache_dir.exists());
        assert!(source.is_file());
    }

    #[test]
    fn inspecting_cover_cache_reports_missing_and_existing_files() {
        let directory = tempfile::tempdir().unwrap();
        let cache_dir = directory.path().join("cache");
        let empty = inspect_directory(&cache_dir).unwrap();
        assert_eq!((empty.files, empty.bytes), (0, 0));
        std::fs::create_dir(&cache_dir).unwrap();
        std::fs::write(cache_dir.join("one.bin"), b"123").unwrap();
        std::fs::write(cache_dir.join("two.bin"), b"45678").unwrap();
        std::fs::create_dir(cache_dir.join("nested")).unwrap();
        let stats = inspect_directory(&cache_dir).unwrap();
        assert_eq!((stats.files, stats.bytes), (2, 8));
        assert_eq!(stats.directory, cache_dir);
    }

    fn image_bytes() -> Vec<u8> {
        let image = image::DynamicImage::new_rgb8(2, 2);
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }
}
