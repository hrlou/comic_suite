//! Eframe update loop and time-based reader behavior.

use super::CBZViewerApp;
use crate::modes::ReaderMode;
use crate::prelude::*;

impl eframe::App for CBZViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        if self.update_comic_move(ctx) {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                    ui.label("Moving comic...");
                });
            });
            return;
        }
        if self.move_reload.is_some() {
            self.update_archive_loading(ctx);
            if self.move_reload.is_some() {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.spinner();
                        ui.label("Reloading moved comic...");
                    });
                });
                return;
            }
        }
        use crate::controls::ControlAction;
        crate::controls::set_context_controls(ctx, &self.config.controls);
        self.remember_reader_view();
        let editor_dialog_open =
            self.mode == ReaderMode::ComicEditor && self.manifest_editor_state.has_open_dialog();
        if self.mode != ReaderMode::Settings
            && !editor_dialog_open
            && !ctx.egui_wants_keyboard_input()
        {
            if self.config.controls.consume(ctx, ControlAction::Home) {
                self.mode = ReaderMode::Home;
            } else if self.config.controls.consume(ctx, ControlAction::Browse) {
                self.mode = ReaderMode::FolderBrowser;
            } else if self.archive_path.is_some()
                && self.config.controls.consume(ctx, ControlAction::Reader)
            {
                self.mode = ReaderMode::ImageView;
            } else {
                self.handle_editor_and_thumbnail_shortcuts(ctx);
            }
        }

        if self.mode != ReaderMode::Settings
            && !editor_dialog_open
            && self.archive_path.is_some()
            && !ctx.egui_wants_keyboard_input()
        {
            if self.config.controls.consume(ctx, ControlAction::DualPage) {
                crate::ui::toolbar::set_double_page_mode(
                    self,
                    !self.image_view_mode.double_page_mode,
                );
            }
        }

        self.handle_save_shortcut(ctx);
        self.handle_comic_shortcuts(ctx);

        self.remember_reader_view();
        self.display_top_bar(ui);
        self.handle_unload_navigation(ctx);

        ctx.input(|input| {
            if self.mode == ReaderMode::ComicEditor {
                self.manifest_editor_state
                    .queue_dropped_files(input.raw.dropped_files.iter().cloned());
            } else {
                for file in &input.raw.dropped_files {
                    let path = file.path();
                    if !path.as_os_str().is_empty() {
                        self.new_page = Some(path.to_path_buf());
                    }
                }
            }
        });

        self.update_archive_loading(ctx);

        if self.mode == ReaderMode::FolderBrowser {
            self.persist_folder_browser_directory();
        }
        self.update_window_title(ctx);
        self.display_bottom_bar(ui);

        if self.mode != ReaderMode::Settings {
            self.rebinding_control = None;
            self.control_binding_error = None;
        }
        if self.mode != ReaderMode::ImageView && self.mode != ReaderMode::Settings {
            self.inspection_return = None;
            self.image_view_mode.inspection_pair = None;
        }

        if self.last_displayed_mode != self.mode {
            match self.mode {
                ReaderMode::FolderBrowser => {
                    self.home_mode.clear_memory_cache();
                    if let Err(error) = self.folder_browser.refresh_current_directory()
                        && let Ok(mut logger) = self.ui_logger.lock()
                    {
                        logger.warn(format!("Could not refresh folder browser: {error}"), None);
                    }
                }
                ReaderMode::Home => self.home_mode.clear_memory_cache(),
                ReaderMode::ImageView
                | ReaderMode::ThumbnailGrid
                | ReaderMode::ComicEditor
                | ReaderMode::Settings
                | ReaderMode::PluginSearch => {}
            }
            self.last_displayed_mode = self.mode;
        }

        if !matches!(self.mode, ReaderMode::ComicEditor | ReaderMode::Settings)
            && let Some(archive) = self.archive.clone()
        {
            self.preload_images(ctx, archive);
        }

        if self.mode == ReaderMode::Settings {
            self.show_settings(ui);
        } else if self.mode == ReaderMode::FolderBrowser {
            self.display_folder_browser(ui);
        } else if self.mode == ReaderMode::ComicEditor {
            self.display_manifest_editor(ui);
        } else if self.pending_archive_load.is_some() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                    ui.label("Loading comic...");
                });
            });
        } else if self.mode == ReaderMode::PluginSearch
            || (self.total_pages > 0 && self.mode != ReaderMode::Home)
        {
            self.show_reader_mode(ui);
        } else {
            self.display_main_empty(ui);
        }

        self.update_slideshow();

        self.display_diagnostics(ctx);
        self.display_message_log(ctx);
        self.show_about(ctx);
        self.on_changes(ctx);
        self.show_comic_export_progress(ctx);

        if let Ok(mut logger) = self.ui_logger.lock() {
            logger.clear_expired();
        }

        if self.show_slideshow_interval_popup {
            egui::Window::new("Set Slideshow Interval")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Seconds per slide:");
                    let mut interval = self.slideshow_interval_secs;
                    if ui
                        .add(egui::DragValue::new(&mut interval).range(1.0..=60.0))
                        .changed()
                    {
                        let previous = self.config.slideshow_interval_secs;
                        self.config.slideshow_interval_secs = interval;
                        match self.config.save() {
                            Ok(()) => self.slideshow_interval_secs = interval,
                            Err(error) => {
                                self.config.slideshow_interval_secs = previous;
                                if let Ok(mut logger) = self.ui_logger.lock() {
                                    logger.error(format!("Failed to save settings: {error}"), None);
                                }
                            }
                        }
                    }
                    if ui.button("OK").clicked() {
                        self.show_slideshow_interval_popup = false;
                    }
                });
        }
    }
}

impl CBZViewerApp {
    fn handle_unload_navigation(&mut self, ctx: &egui::Context) {
        if !self.config.unload_comic_on_navigation
            || self.mode == self.last_displayed_mode
            || !matches!(self.mode, ReaderMode::Home | ReaderMode::FolderBrowser)
        {
            return;
        }
        if self.manifest_editor_state.has_open_dialog() {
            self.mode = ReaderMode::ComicEditor;
            if let Ok(mut logger) = self.ui_logger.lock() {
                logger.warn("Close the editor dialog before navigating away.", None);
            }
            return;
        }
        if self.manifest_editor_state.has_unsaved_changes() {
            self.pending_archive_load = None;
            self.new_page = None;
            self.open_editor_on_load = false;
            self.pending_editor_navigation = Some(self.mode);
            self.mode = ReaderMode::ComicEditor;
            self.manifest_editor_state.confirm_navigation();
            return;
        }
        self.unload_comic(ctx);
    }

    fn unload_comic(&mut self, ctx: &egui::Context) {
        self.pending_archive_load = None;
        self.new_page = None;
        self.open_editor_on_load = false;
        self.archive_path = None;
        self.archive = None;
        self.web_cache_monitor = None;
        self.filenames = None;
        self.current_page = 0;
        self.total_pages = 0;
        self.has_remote_pages = false;
        self.image_lru = new_image_cache(CACHE_SIZE);
        self.loading_pages = Arc::new(Mutex::new(HashSet::new()));
        self.failed_pages = Arc::new(Mutex::new(std::collections::HashMap::new()));
        self.image_view_mode = crate::modes::ImageViewMode::new();
        self.thumbnail_mode = crate::modes::ThumbnailMode::new();
        self.manifest_editor_state.discard();
        self.pending_editor_navigation = None;
        self.inspection_return = None;
        self.slideshow_mode = false;
        self.on_goto_page = false;
        self.on_save_image = false;
        self.on_save_comic = false;
        self.on_move_comic = false;
        self.page_goto_box = "1".into();
        crate::modes::thumbnail_mode::clear_grid_texture_cache(ctx);
    }

    fn handle_save_shortcut(&mut self, ctx: &egui::Context) {
        use crate::controls::ControlAction;
        if (self.can_save_editor_changes() || self.can_save_current_page())
            && (!ctx.egui_wants_keyboard_input()
                || self
                    .config
                    .controls
                    .binding(ControlAction::SavePage)
                    .has_command_modifier())
            && self.config.controls.consume(ctx, ControlAction::SavePage)
        {
            if self.mode == ReaderMode::ComicEditor {
                self.manifest_editor_state.request_save();
            } else {
                self.on_save_image = true;
            }
        }
    }

    fn handle_comic_shortcuts(&mut self, ctx: &egui::Context) {
        use crate::controls::ControlAction;
        if ctx.any_popup_open() || self.mode == ReaderMode::Settings {
            return;
        }
        for (action, enabled) in [
            (ControlAction::SaveComic, self.can_export_comic()),
            (ControlAction::MoveComic, self.can_move_comic()),
            (ControlAction::BookmarkComic, self.archive_path.is_some()),
        ] {
            if enabled
                && (!ctx.egui_wants_keyboard_input()
                    || self.config.controls.binding(action).has_command_modifier())
                && self.config.controls.consume(ctx, action)
            {
                match action {
                    ControlAction::SaveComic => self.on_save_comic = true,
                    ControlAction::MoveComic => self.on_move_comic = true,
                    ControlAction::BookmarkComic => {
                        if let Some(path) = self.archive_path.clone() {
                            crate::modes::home_mode::toggle_bookmark(
                                &mut self.config,
                                &path,
                                Arc::clone(&self.ui_logger),
                            );
                        }
                    }
                    _ => unreachable!(),
                }
                break;
            }
        }
    }

    fn update_archive_loading(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.new_page.take() {
            let (sender, receiver) = std::sync::mpsc::channel();
            let load_path = path.clone();
            let repaint = ctx.clone();
            let runtime = tokio::runtime::Handle::current();
            let worker = tokio::task::spawn_blocking(move || {
                runtime
                    .block_on(ImageArchive::process_with_web_cache(&load_path, false))
                    .map_err(AppError::from)
                    .map(|archive| {
                        let filenames = archive.list_images();
                        (archive, filenames)
                    })
            });
            tokio::spawn(async move {
                let result = worker.await.unwrap_or_else(|error| {
                    Err(AppError::TaskFailed(format!(
                        "Archive loading task failed: {error}"
                    )))
                });
                let _ = sender.send(result);
                repaint.request_repaint();
            });
            self.pending_archive_load = Some(super::PendingArchiveLoad {
                path,
                open_editor: std::mem::take(&mut self.open_editor_on_load),
                receiver,
            });
        }

        let Some(pending) = &self.pending_archive_load else {
            return;
        };
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(AppError::TaskFailed(
                "Archive loading task stopped unexpectedly".into(),
            )),
        };
        let pending = self.pending_archive_load.take().expect("load was pending");
        match result {
            Ok((archive, filenames)) => {
                let reload = self
                    .move_reload
                    .take()
                    .filter(|reload| reload.path == pending.path);
                self.open_editor_on_load = pending.open_editor;
                self.apply_loaded_file(pending.path, archive, filenames);
                if let Some(reload) = reload {
                    self.current_page = reload.page.min(self.total_pages.saturating_sub(1));
                    self.mode = reload.mode;
                    self.image_view_mode.on_page_changed();
                }
            }
            Err(error) => {
                self.move_reload = None;
                if let Ok(mut logger) = self.ui_logger.lock() {
                    logger.error(format!("Failed to load file: {error}"), None);
                }
            }
        }
    }

    fn handle_editor_and_thumbnail_shortcuts(&mut self, ctx: &egui::Context) {
        use crate::controls::ControlAction;
        if self.archive_path.is_none()
            || self.mode == ReaderMode::Settings
            || ctx.egui_wants_keyboard_input()
            || ctx.any_popup_open()
            || (self.mode == ReaderMode::ComicEditor
                && self.manifest_editor_state.has_open_dialog())
        {
            return;
        }

        if self.config.controls.consume(ctx, ControlAction::Editor) {
            self.mode = ReaderMode::ComicEditor;
        } else if self.config.controls.consume(ctx, ControlAction::Thumbnails) {
            self.mode = ReaderMode::ThumbnailGrid;
        }
    }

    fn update_slideshow(&mut self) {
        if !self.slideshow_mode || self.total_pages == 0 {
            return;
        }

        let now = std::time::Instant::now();
        if self.current_page >= self.total_pages {
            self.current_page = 0;
        }
        if now.duration_since(self.slideshow_last_tick).as_secs_f32()
            >= self.slideshow_interval_secs
        {
            self.goto_next_page();
            self.slideshow_last_tick = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::ControlAction;

    #[test]
    fn remembering_reader_view_ignores_non_reader_modes() {
        let mut app = CBZViewerApp::default();
        app.mode = ReaderMode::ThumbnailGrid;
        app.remember_reader_view();
        assert!(app.last_view_was_grid);
        for mode in [
            ReaderMode::Home,
            ReaderMode::FolderBrowser,
            ReaderMode::Settings,
            ReaderMode::ComicEditor,
        ] {
            app.mode = mode;
            app.remember_reader_view();
            assert!(app.last_view_was_grid);
        }
        app.mode = ReaderMode::ImageView;
        app.remember_reader_view();
        assert!(!app.last_view_was_grid);
    }

    #[tokio::test]
    async fn home_and_folder_navigation_unload_only_when_enabled() {
        for target in [ReaderMode::Home, ReaderMode::FolderBrowser] {
            for enabled in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let archive = ImageArchive::process_with_web_cache(directory.path(), false)
                    .await
                    .unwrap();
                let mut app = CBZViewerApp::default();
                app.archive_path = Some(directory.path().to_path_buf());
                app.archive = Some(Arc::new(Mutex::new(archive)));
                app.filenames = Some(Arc::new(vec!["page.png".into()]));
                app.total_pages = 1;
                app.slideshow_mode = true;
                app.last_displayed_mode = ReaderMode::ImageView;
                app.mode = target;
                app.config.unload_comic_on_navigation = enabled;
                let old_cache = app.image_lru.clone();
                app.handle_unload_navigation(&egui::Context::default());
                assert_eq!(app.mode, target);
                assert_eq!(app.archive.is_none(), enabled);
                assert_eq!(app.archive_path.is_none(), enabled);
                assert_eq!(app.filenames.is_none(), enabled);
                assert_eq!(app.total_pages, if enabled { 0 } else { 1 });
                assert_eq!(app.slideshow_mode, !enabled);
                assert_eq!(Arc::ptr_eq(&old_cache, &app.image_lru), !enabled);
            }
        }
    }

    #[test]
    fn navigating_away_with_unsaved_editor_changes_requests_confirmation() {
        let mut app = CBZViewerApp::default();
        app.archive_path = Some("comic.cbz".into());
        app.manifest_editor_state.mark_dirty_for_test();
        app.last_displayed_mode = ReaderMode::ComicEditor;
        app.mode = ReaderMode::FolderBrowser;
        app.handle_unload_navigation(&egui::Context::default());
        assert_eq!(app.mode, ReaderMode::ComicEditor);
        assert_eq!(
            app.pending_editor_navigation,
            Some(ReaderMode::FolderBrowser)
        );
        assert!(app.manifest_editor_state.has_open_dialog());
        assert!(app.manifest_editor_state.has_unsaved_changes());
        assert!(app.archive_path.is_some());
    }

    #[test]
    fn leaving_reader_cancels_pending_archive_load() {
        let mut app = CBZViewerApp::default();
        let (_sender, receiver) = std::sync::mpsc::channel();
        app.pending_archive_load = Some(super::super::PendingArchiveLoad {
            path: "pending.cbz".into(),
            open_editor: false,
            receiver,
        });
        app.last_displayed_mode = ReaderMode::ImageView;
        app.mode = ReaderMode::Home;
        app.handle_unload_navigation(&egui::Context::default());
        assert!(!app.archive_loading());
    }

    #[test]
    fn loading_from_home_is_not_cancelled_without_navigation() {
        let mut app = CBZViewerApp::default();
        let (_sender, receiver) = std::sync::mpsc::channel();
        app.pending_archive_load = Some(super::super::PendingArchiveLoad {
            path: "pending.cbz".into(),
            open_editor: false,
            receiver,
        });
        app.handle_unload_navigation(&egui::Context::default());
        assert!(app.archive_loading());
    }

    #[test]
    fn unloaded_comic_restores_default_window_title() {
        let ctx = egui::Context::default();
        let app = CBZViewerApp::default();
        let output = ctx.run_ui(egui::RawInput::default(), |_| {
            app.update_window_title(&ctx);
        });
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.iter().any(|command| {
            matches!(command, egui::ViewportCommand::Title(title) if title == NAME)
        }));
        output.drop_without_applying_deltas();
    }

    #[tokio::test]
    async fn save_shortcut_routes_by_mode_and_respects_focus_and_dialogs() {
        let mut app = CBZViewerApp::default();
        let directory = tempfile::tempdir().unwrap();
        let archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        app.archive_path = Some(directory.path().to_path_buf());
        app.archive = Some(Arc::new(Mutex::new(archive)));
        app.filenames = Some(Arc::new(vec!["page.png".into()]));
        app.total_pages = 1;
        let press = |app: &mut CBZViewerApp, key, modifiers, focused| {
            let ctx = egui::Context::default();
            ctx.begin_pass(egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            });
            if focused {
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("text")));
            }

            app.handle_save_shortcut(&ctx);
            ctx.end_pass().drop_without_applying_deltas();
        };
        app.mode = ReaderMode::ComicEditor;
        press(&mut app, egui::Key::S, egui::Modifiers::CTRL, true);
        assert!(app.manifest_editor_state.has_save_request());
        assert!(!app.on_save_image);
        app.manifest_editor_state.discard();
        app.config
            .controls
            .assign(ControlAction::SavePage, egui::Key::P, egui::Modifiers::ALT)
            .unwrap();
        press(&mut app, egui::Key::S, egui::Modifiers::CTRL, false);
        assert!(!app.manifest_editor_state.has_save_request());
        press(&mut app, egui::Key::P, egui::Modifiers::ALT, true);
        assert!(app.manifest_editor_state.has_save_request());
        app.mode = ReaderMode::ImageView;
        app.manifest_editor_state.discard();
        press(&mut app, egui::Key::P, egui::Modifiers::ALT, false);
        assert!(app.on_save_image);
        assert!(!app.manifest_editor_state.has_save_request());
        for mode in [
            ReaderMode::Home,
            ReaderMode::FolderBrowser,
            ReaderMode::Settings,
        ] {
            app.mode = mode;
            app.on_save_image = false;
            press(&mut app, egui::Key::P, egui::Modifiers::ALT, false);
            assert!(!app.on_save_image, "{mode:?}");
            assert!(!app.manifest_editor_state.has_save_request(), "{mode:?}");
            assert!(!app.can_save_current_page(), "{mode:?}");
        }
        app.mode = ReaderMode::ThumbnailGrid;
        press(&mut app, egui::Key::P, egui::Modifiers::ALT, false);
        assert!(app.on_save_image);
        app.on_save_image = false;
        app.current_page = 1;
        press(&mut app, egui::Key::P, egui::Modifiers::ALT, false);
        assert!(!app.on_save_image);
        assert!(!app.can_save_current_page());
        app.archive = None;
        app.mode = ReaderMode::ComicEditor;
        press(&mut app, egui::Key::P, egui::Modifiers::ALT, false);
        assert!(!app.manifest_editor_state.has_save_request());
        assert!(!app.can_save_editor_changes());
    }

    #[tokio::test]
    async fn comic_shortcuts_route_and_move_is_disabled_for_folders_and_dirty_editor() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("comic.cbz");
        std::fs::write(&file, b"comic").unwrap();
        let archive = ImageArchive::process_with_web_cache(directory.path(), false)
            .await
            .unwrap();
        let mut app = CBZViewerApp::default();
        app.archive = Some(Arc::new(Mutex::new(archive)));
        app.archive_path = Some(file);
        app.filenames = Some(Arc::new(vec!["page.png".to_owned()]));
        app.total_pages = 1;
        app.mode = ReaderMode::ImageView;
        let press = |app: &mut CBZViewerApp, key, focused| {
            let ctx = egui::Context::default();
            ctx.begin_pass(egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        ctrl: true,
                        shift: true,
                        ..egui::Modifiers::NONE
                    },
                }],
                ..Default::default()
            });
            if focused {
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("field")));
            }
            app.handle_save_shortcut(&ctx);
            app.handle_comic_shortcuts(&ctx);
            ctx.end_pass().drop_without_applying_deltas();
        };
        press(&mut app, egui::Key::S, true);
        assert!(app.on_save_comic);
        assert!(!app.on_save_image);
        app.on_save_comic = false;
        press(&mut app, egui::Key::M, false);
        assert!(app.on_move_comic);
        app.on_move_comic = false;
        app.archive_path = Some(directory.path().to_owned());
        assert!(!app.can_move_comic());
        press(&mut app, egui::Key::M, false);
        assert!(!app.on_move_comic);
        app.archive_path = Some(directory.path().join("comic.cbz"));
        app.mode = ReaderMode::ComicEditor;
        app.manifest_editor_state.mark_dirty_for_test();
        assert!(!app.can_move_comic());
        press(&mut app, egui::Key::M, false);
        assert!(!app.on_move_comic);
        app.mode = ReaderMode::Settings;
        press(&mut app, egui::Key::S, false);
        assert!(!app.on_save_comic);
    }

    #[tokio::test]
    async fn archive_loading_runs_in_background_and_reports_failure() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = CBZViewerApp::default();
        app.new_page = Some(directory.path().to_path_buf());
        app.open_editor_on_load = true;
        let ctx = egui::Context::default();
        app.update_archive_loading(&ctx);
        assert!(app.archive_loading());
        let pending = app.pending_archive_load.take().unwrap();
        assert!(pending.open_editor);
        let (archive, filenames) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                match pending.receiver.try_recv() {
                    Ok(result) => break result,
                    Err(std::sync::mpsc::TryRecvError::Empty) => tokio::task::yield_now().await,
                    Err(error) => panic!("archive loading channel failed: {error}"),
                }
            }
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(archive.path, directory.path());
        assert!(filenames.is_empty());

        let (sender, receiver) = std::sync::mpsc::channel();
        sender
            .send(Err(AppError::Other("test failure".into())))
            .unwrap();
        app.pending_archive_load = Some(super::super::PendingArchiveLoad {
            path: directory.path().to_path_buf(),
            open_editor: false,
            receiver,
        });
        app.update_archive_loading(&ctx);
        assert!(!app.archive_loading());
        assert!(matches!(
            &app.ui_logger.lock().unwrap().message,
            Some((message, crate::ui::log::UiLogLevel::Error)) if message.contains("test failure")
        ));
    }

    fn press(app: &mut CBZViewerApp, key: egui::Key, focused: bool) {
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        });
        if focused {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("text")));
        }
        app.handle_editor_and_thumbnail_shortcuts(&ctx);
        ctx.end_pass().drop_without_applying_deltas();
    }

    #[test]
    fn mode_shortcuts_require_a_comic_and_respect_focus_and_settings() {
        let mut app = CBZViewerApp::default();
        press(&mut app, egui::Key::G, false);
        assert_eq!(app.mode, ReaderMode::Home);
        app.archive_path = Some("comic.cbz".into());
        press(&mut app, egui::Key::G, true);
        assert_eq!(app.mode, ReaderMode::Home);
        press(&mut app, egui::Key::G, false);
        assert_eq!(app.mode, ReaderMode::ComicEditor);
        press(&mut app, egui::Key::K, false);
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        app.mode = ReaderMode::Settings;
        press(&mut app, egui::Key::G, false);
        assert_eq!(app.mode, ReaderMode::Settings);
        app.mode = ReaderMode::ImageView;
        press(&mut app, egui::Key::K, false);
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        app.config
            .controls
            .assign(ControlAction::Editor, egui::Key::E, egui::Modifiers::NONE)
            .unwrap();
        app.config
            .controls
            .assign(
                ControlAction::Thumbnails,
                egui::Key::G,
                egui::Modifiers::NONE,
            )
            .unwrap();
        app.mode = ReaderMode::ImageView;
        press(&mut app, egui::Key::K, false);
        assert_eq!(app.mode, ReaderMode::ImageView);
        press(&mut app, egui::Key::G, false);
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        press(&mut app, egui::Key::G, false);
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        press(&mut app, egui::Key::E, false);
        assert_eq!(app.mode, ReaderMode::ComicEditor);
    }
}
