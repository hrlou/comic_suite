//! Persistent last-read page positions, stored separately for each comic path.

use serde::{Deserialize, Serialize};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct SavedPosition {
    path: String,
    page: usize,
}

pub(crate) fn load(comic: &Path) -> Result<Option<usize>, String> {
    let comic = normalized_path(comic);
    let path = cache_path(&cache_directory()?, &comic);
    load_from(&path, &comic)
}

fn load_from(path: &Path, comic: &Path) -> Result<Option<usize>, String> {
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not read saved page position {}: {error}",
                path.display()
            ));
        }
    };
    let saved: SavedPosition = toml::from_str(&contents).map_err(|error| {
        format!(
            "Could not parse saved page position {}: {error}",
            path.display()
        )
    })?;
    if saved.path != comic.to_string_lossy() {
        return Ok(None);
    }
    Ok(Some(saved.page))
}

pub(crate) fn save(comic: &Path, page: usize) -> Result<(), String> {
    let comic = normalized_path(comic);
    save_to(&cache_directory()?, &comic, page)
}

pub(crate) fn clear() -> Result<(), String> {
    clear_directory(&cache_directory()?)
}

fn clear_directory(cache_dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(cache_dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not clear saved page positions at {}: {error}",
            cache_dir.display()
        )),
    }
}

fn save_to(cache_dir: &Path, comic: &Path, page: usize) -> Result<(), String> {
    let path = cache_path(cache_dir, comic);
    let cache_dir = path
        .parent()
        .ok_or_else(|| "Page position cache path has no parent directory".to_string())?;
    std::fs::create_dir_all(cache_dir)
        .map_err(|error| format!("Could not create {}: {error}", cache_dir.display()))?;

    let contents = toml::to_string(&SavedPosition {
        path: comic.to_string_lossy().into_owned(),
        page,
    })
    .map_err(|error| format!("Could not serialize saved page position: {error}"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(cache_dir)
        .map_err(|error| format!("Could not create a temporary page-position file: {error}"))?;
    temporary
        .write_all(contents.as_bytes())
        .map_err(|error| format!("Could not write saved page position: {error}"))?;
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not store {}: {}", path.display(), error.error))?;
    Ok(())
}

fn cache_directory() -> Result<PathBuf, String> {
    directories::ProjectDirs::from("com", "comic-suite", "Comic Suite")
        .map(|dirs| dirs.cache_dir().join("reading-positions"))
        .ok_or_else(|| "Unable to determine the reading-position cache directory".to_string())
}

fn normalized_path(comic: &Path) -> PathBuf {
    std::fs::canonicalize(comic).unwrap_or_else(|_| comic.to_path_buf())
}

fn cache_path(cache_dir: &Path, comic: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    comic.hash(&mut hasher);
    cache_dir.join(format!("{:016x}.toml", hasher.finish()))
}

#[cfg(test)]
mod tests {
    use super::{cache_path, clear_directory, load_from, normalized_path, save_to};
    use std::fs;
    use std::path::Path;

    #[test]
    fn page_positions_are_persisted_separately_for_each_comic() {
        let directory = tempfile::tempdir().unwrap();
        let cache_dir = directory.path().join("cache");
        let first = directory.path().join("first.cbz");
        let second = directory.path().join("second.cbz");
        fs::write(&first, []).unwrap();
        fs::write(&second, []).unwrap();
        let first = normalized_path(&first);
        let second = normalized_path(&second);
        let first_cache = cache_path(&cache_dir, &first);
        let second_cache = cache_path(&cache_dir, &second);

        assert_eq!(load_from(&first_cache, &first).unwrap(), None);
        save_to(&cache_dir, &first, 17).unwrap();
        save_to(&cache_dir, &second, 3).unwrap();

        assert_eq!(load_from(&first_cache, &first).unwrap(), Some(17));
        assert_eq!(load_from(&second_cache, &second).unwrap(), Some(3));
    }

    #[test]
    fn cache_paths_are_distinct_for_distinct_comic_paths() {
        let first = cache_path(Path::new("cache"), Path::new("one.cbz"));
        let second = cache_path(Path::new("cache"), Path::new("two.cbz"));
        assert_ne!(first, second);
    }

    #[test]
    fn clearing_positions_preserves_other_caches_and_allows_saving_again() {
        let directory = tempfile::tempdir().unwrap();
        let positions = directory.path().join("reading-positions");
        let other_cache = directory.path().join("cover-thumbnails");
        let first = Path::new("first.cbz");
        let second = Path::new("second.cbz");
        fs::create_dir(&other_cache).unwrap();
        fs::write(other_cache.join("cover"), []).unwrap();
        clear_directory(&positions).unwrap();
        save_to(&positions, first, 17).unwrap();
        save_to(&positions, second, 3).unwrap();

        clear_directory(&positions).unwrap();

        assert_eq!(
            load_from(&cache_path(&positions, first), first).unwrap(),
            None
        );
        assert_eq!(
            load_from(&cache_path(&positions, second), second).unwrap(),
            None
        );
        assert!(other_cache.join("cover").exists());
        save_to(&positions, first, 5).unwrap();
        assert_eq!(
            load_from(&cache_path(&positions, first), first).unwrap(),
            Some(5)
        );
    }

    #[test]
    fn clearing_positions_reports_invalid_cache_directory() {
        let directory = tempfile::tempdir().unwrap();
        let positions = directory.path().join("reading-positions");
        fs::write(&positions, []).unwrap();

        assert!(clear_directory(&positions).is_err());
        assert!(positions.is_file());
    }
}
