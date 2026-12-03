//! Move a comic archive without overwriting an existing destination.

use super::{CBZViewerApp, MoveReload, PendingComicMove};
use crate::prelude::*;
use std::path::Path;

impl CBZViewerApp {
    pub(super) fn start_comic_move(&mut self, directory: PathBuf, ctx: &Context) {
        let (Some(source), Some(archive)) = (self.archive_path.clone(), self.archive.clone())
        else {
            return;
        };
        let Some(name) = source.file_name() else {
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.error("The comic path has no file name.", None);
            }
            return;
        };
        let destination = directory.join(name);
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_source = source.clone();
        let worker_destination = destination.clone();
        let repaint = ctx.clone();
        let worker = tokio::task::spawn_blocking(move || {
            let _guard = archive
                .lock()
                .map_err(|_| "Comic archive lock was poisoned.".to_owned())?;
            move_archive(&worker_source, &worker_destination)
        });
        tokio::spawn(async move {
            let result = worker
                .await
                .unwrap_or_else(|error| Err(format!("Comic move task failed: {error}")));
            let _ = sender.send(result);
            repaint.request_repaint();
        });
        self.pending_comic_move = Some(PendingComicMove {
            source,
            destination,
            page: self.current_page,
            mode: self.mode,
            receiver,
        });
        ctx.request_repaint();
    }

    pub(super) fn update_comic_move(&mut self, ctx: &Context) -> bool {
        let Some(pending) = self.pending_comic_move.as_ref() else {
            return false;
        };
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Comic move task stopped unexpectedly.".to_owned())
            }
        };
        let pending = self.pending_comic_move.take().expect("move was pending");
        match result {
            Ok(()) => {
                self.config
                    .replace_comic_path(&pending.source, &pending.destination);
                if let Err(error) = self.config.save()
                    && let Ok(mut logger) = self.ui_logger.lock()
                {
                    logger.warn(format!("Comic moved, but bookmarks and recent paths could not be saved: {error}"), None);
                }
                if let Err(error) =
                    crate::cache::resume_cache::save(&pending.destination, pending.page)
                    && let Ok(mut logger) = self.ui_logger.lock()
                {
                    logger.warn(
                        format!(
                            "Comic moved, but its reading position could not be saved: {error}"
                        ),
                        None,
                    );
                }
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.info(
                        format!("Moved comic to {}", pending.destination.display()),
                        None,
                    );
                }
                self.archive = None;
                self.archive_path = Some(pending.destination.clone());
                self.move_reload = Some(MoveReload {
                    path: pending.destination.clone(),
                    page: pending.page,
                    mode: pending.mode,
                });
                self.new_page = Some(pending.destination);
                ctx.request_repaint();
            }
            Err(error) => {
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.error(format!("Could not move comic: {error}"), None);
                }
            }
        }
        false
    }
}

fn move_archive(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(source)
        .map_err(|error| format!("Could not inspect {}: {error}", source.display()))?;
    if !metadata.file_type().is_file() {
        return Err("Only regular comic archive files can be moved.".into());
    }
    let mut input = std::fs::File::open(source)
        .map_err(|error| format!("Could not open {}: {error}", source.display()))?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| format!("Could not create {}: {error}", destination.display()))?;
    let result = std::io::copy(&mut input, &mut output)
        .and_then(|_| output.sync_all())
        .and_then(|_| output.set_permissions(metadata.permissions()));
    drop(output);
    drop(input);
    let result = result
        .map_err(|error| format!("Could not copy comic to {}: {error}", destination.display()))
        .and_then(|()| {
            std::fs::remove_file(source)
                .map_err(|error| format!("Could not remove original {}: {error}", source.display()))
        });
    if let Err(error) = result {
        return match std::fs::remove_file(destination) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(format!(
                "{error}; could not remove incomplete copy {}: {cleanup}",
                destination.display()
            )),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_copies_contents_and_rejects_existing_destinations() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.cbz");
        let destination = temp.path().join("destination.cbz");
        std::fs::write(&source, b"comic data").unwrap();
        std::fs::write(&destination, b"other").unwrap();
        assert!(move_archive(&source, &destination).is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"comic data");
        assert_eq!(std::fs::read(&destination).unwrap(), b"other");
        std::fs::remove_file(&destination).unwrap();
        move_archive(&source, &destination).unwrap();
        assert!(!source.exists());
        assert_eq!(std::fs::read(destination).unwrap(), b"comic data");
    }

    #[test]
    fn move_rejects_folders_and_same_path() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.cbz");
        std::fs::write(&source, b"comic").unwrap();
        assert!(move_archive(&source, &source).is_err());
        assert!(move_archive(temp.path(), &temp.path().join("folder")).is_err());
        assert_eq!(std::fs::read(source).unwrap(), b"comic");
    }

    #[tokio::test]
    async fn moved_comic_can_be_reopened_with_its_pages() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("comic.cbz");
        let destination_dir = temp.path().join("destination");
        std::fs::create_dir(&destination_dir).unwrap();
        let destination = destination_dir.join("comic.cbz");
        let file = std::fs::File::create(&source).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("page.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"page data").unwrap();
        zip.finish().unwrap();

        let archive = ImageArchive::process_with_web_cache(&source, false)
            .await
            .unwrap();
        assert_eq!(archive.list_images(), vec!["page.png"]);
        drop(archive);
        move_archive(&source, &destination).unwrap();
        let mut reloaded = ImageArchive::process_with_web_cache(&destination, false)
            .await
            .unwrap();
        assert_eq!(reloaded.list_images(), vec!["page.png"]);
        assert_eq!(
            reloaded.read_image_by_name("page.png").await.unwrap(),
            b"page data"
        );
    }
}
