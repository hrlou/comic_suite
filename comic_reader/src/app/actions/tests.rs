use super::*;
use std::{cell::Cell, io::Write};

#[tokio::test]
async fn move_request_opens_dialog_independently_and_starts_move() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("comic.cbz");
    let destination_dir = directory.path().join("destination");
    std::fs::create_dir(&destination_dir).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&source).unwrap());
    zip.start_file("page.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"page data").unwrap();
    zip.finish().unwrap();

    let archive = ImageArchive::process_with_web_cache(&source, false)
        .await
        .unwrap();
    let mut app = CBZViewerApp::default();
    app.filenames = Some(Arc::new(archive.list_images()));
    app.archive = Some(Arc::new(Mutex::new(archive)));
    app.archive_path = Some(source.clone());
    let ctx = egui::Context::default();

    app.on_move_comic = true;
    let dialog_opened = Cell::new(false);
    app.on_changes_with_move_dialog(&ctx, || {
        dialog_opened.set(true);
        None
    });
    assert!(dialog_opened.get());
    assert!(!app.on_move_comic);
    assert!(app.pending_comic_move.is_none());
    assert!(source.exists());

    app.on_move_comic = true;
    app.on_changes_with_move_dialog(&ctx, || Some(destination_dir.clone()));
    assert!(!app.on_move_comic);
    let pending = app.pending_comic_move.take().expect("move must start");
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match pending.receiver.try_recv() {
                Ok(result) => break result,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(error) => panic!("move worker disconnected: {error}"),
            }
        }
    })
    .await
    .expect("move worker timed out");
    result.expect("move should succeed");
    let destination = destination_dir.join("comic.cbz");
    assert!(!source.exists());
    let mut reloaded = ImageArchive::process_with_web_cache(&destination, false)
        .await
        .unwrap();
    assert_eq!(reloaded.list_images(), vec!["page.png"]);
    assert_eq!(
        reloaded.read_image_by_name("page.png").await.unwrap(),
        b"page data"
    );
}

#[tokio::test]
async fn disabled_move_does_not_open_dialog() {
    let directory = tempfile::tempdir().unwrap();
    let archive = ImageArchive::process_with_web_cache(directory.path(), false)
        .await
        .unwrap();
    let mut app = CBZViewerApp::default();
    app.filenames = Some(Arc::new(archive.list_images()));
    app.archive = Some(Arc::new(Mutex::new(archive)));
    app.archive_path = Some(directory.path().to_owned());
    app.on_move_comic = true;
    app.on_changes_with_move_dialog(&egui::Context::default(), || {
        panic!("a folder comic must not open the move dialog")
    });
    assert!(!app.on_move_comic);
    assert!(app.pending_comic_move.is_none());
}
