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

#[tokio::test]
async fn exports_run_in_order_and_continue_after_failure() {
    let directory = tempfile::tempdir().unwrap();
    let mut archives = Vec::new();
    for (name, contents) in [
        ("first", b"first page".as_slice()),
        ("second", b"second page".as_slice()),
    ] {
        let path = directory.path().join(format!("{name}.cbz"));
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("page.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(contents).unwrap();
        zip.finish().unwrap();
        let archive = ImageArchive::process_with_web_cache(&path, false)
            .await
            .unwrap();
        let filenames = Arc::new(archive.list_images());
        archives.push((Arc::new(Mutex::new(archive)), filenames));
    }

    let mut app = CBZViewerApp::default();
    let ctx = egui::Context::default();
    let settings = SpreadExportSettings {
        dual_page_mode: false,
        spread_mode: SpreadMode::Aligned,
        right_to_left: false,
        aligned_spreads: app.image_view_mode.aligned_spreads.clone(),
        custom_spreads: app.image_view_mode.custom_spreads.clone(),
    };
    let failed = directory.path().join("missing").join("failed.cbz");
    let first = directory.path().join("first-export.cbz");
    let second = directory.path().join("second-export.cbz");
    for (index, output_path) in [(0, failed.clone()), (0, first.clone()), (1, second.clone())] {
        app.enqueue_comic_export(
            ComicExportJob {
                archive: archives[index].0.clone(),
                filenames: archives[index].1.clone(),
                spread_settings: settings.clone(),
                output_path,
                has_remote_pages: false,
            },
            &ctx,
        );
    }
    assert_eq!(app.comic_export_queue.len(), 2);
    assert!(!first.exists() && !second.exists());
    let active = app.comic_export_progress.as_ref().unwrap().clone();
    app.start_cbz_conversion(&ctx);
    assert!(Arc::ptr_eq(
        &active,
        app.comic_export_progress.as_ref().unwrap()
    ));
    app.enqueue_comic_export(
        ComicExportJob {
            archive: archives[1].0.clone(),
            filenames: archives[1].1.clone(),
            spread_settings: settings.clone(),
            output_path: first.clone(),
            has_remote_pages: false,
        },
        &ctx,
    );
    assert_eq!(app.comic_export_queue.len(), 2);

    for expected in [&failed, &first, &second] {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let progress = app.comic_export_progress.as_ref().unwrap().lock().unwrap();
                assert_eq!(&progress.output_path, expected);
                if progress.result.is_some() {
                    break;
                }
                drop(progress);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("export timed out");
        if expected != &second {
            app.show_comic_export_progress(&ctx);
        }
        if expected == &failed {
            let active = app.comic_export_progress.as_ref().unwrap().clone();
            let path = directory.path().join("second.cbz");
            let archive = ImageArchive::process_with_web_cache(&path, false)
                .await
                .unwrap();
            let filenames = archive.list_images();
            app.apply_loaded_file_with_save(path, archive, filenames, |_| Ok(()));
            assert!(Arc::ptr_eq(
                &active,
                app.comic_export_progress.as_ref().unwrap()
            ));
            assert_eq!(app.comic_export_queue.len(), 1);
            assert_eq!(app.comic_export_results.len(), 1);
            assert!(app.can_export_comic());
        }
    }
    assert!(app.comic_export_queue.is_empty());
    assert!(app.comic_export_results[0].1.is_err());
    assert!(app.comic_export_results[1].1.is_ok());
    for (path, expected) in [
        (first, b"first page".as_slice()),
        (second, b"second page".as_slice()),
    ] {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut contents = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("0001.png").unwrap(), &mut contents).unwrap();
        assert_eq!(contents, expected);
    }
}
