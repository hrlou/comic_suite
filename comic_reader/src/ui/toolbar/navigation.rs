//! Current-page navigation and mode switching controls.

use crate::{modes::ReaderMode, prelude::*};

fn view_toggle(
    mode: ReaderMode,
    last_view_was_grid: bool,
) -> (&'static str, &'static str, ReaderMode) {
    match mode {
        ReaderMode::ThumbnailGrid => ("\u{f009}", "Switch to image view", ReaderMode::ImageView),
        ReaderMode::ImageView => (
            "\u{f03e}",
            "Switch to thumbnail grid",
            ReaderMode::ThumbnailGrid,
        ),
        _ if last_view_was_grid => (
            "\u{f009}",
            "Return to thumbnail grid",
            ReaderMode::ThumbnailGrid,
        ),
        _ => ("\u{f03e}", "Return to image view", ReaderMode::ImageView),
    }
}

fn view_is_selected(mode: ReaderMode) -> bool {
    matches!(mode, ReaderMode::ImageView | ReaderMode::ThumbnailGrid)
}

pub fn ui_navigation(app: &mut CBZViewerApp, ui: &mut Ui) {
    let has_comic = app.archive_path.is_some();
    let timer_btn = ui
        .add_enabled(
            has_comic,
            egui::Button::new("\u{f017}").selected(app.slideshow_mode),
        )
        .on_hover_text(format!(
            "Slideshow ({}s). Right-click to change interval.",
            app.slideshow_interval_secs
        ));
    if timer_btn.clicked() {
        app.slideshow_mode = !app.slideshow_mode;
    }
    if timer_btn.secondary_clicked() {
        app.show_slideshow_interval_popup = true;
    }
    let direction_label = if app.image_view_mode.right_to_left {
        "\u{f191}"
    } else {
        "\u{f152}"
    };
    if ui
        .add_enabled(has_comic, egui::Button::new(direction_label))
        .on_hover_text(if app.image_view_mode.right_to_left {
            "Reading direction: right to left"
        } else {
            "Reading direction: left to right"
        })
        .clicked()
    {
        set_reading_direction(app, !app.image_view_mode.right_to_left);
    }
    if ui
        .add_enabled(
            has_comic,
            egui::Button::new("\u{f518}").selected(app.image_view_mode.double_page_mode),
        )
        .on_hover_text("Dual-page layout")
        .clicked()
    {
        set_double_page_mode(app, !app.image_view_mode.double_page_mode);
    }
    ui.separator();
    ui_view_controls(app, ui);
    if ui
        .selectable_label(app.mode == ReaderMode::FolderBrowser, "\u{f07b}")
        .on_hover_text("Browse folders")
        .clicked()
    {
        app.mode = if app.mode == ReaderMode::FolderBrowser {
            if has_comic {
                ReaderMode::ImageView
            } else {
                ReaderMode::Home
            }
        } else {
            ReaderMode::FolderBrowser
        };
    }
    if ui
        .selectable_label(app.mode == ReaderMode::Home, "\u{f015}")
        .on_hover_text("Home")
        .clicked()
    {
        app.mode = ReaderMode::Home;
    }
    if app.plugin_mode_available()
        && ui
            .selectable_label(app.mode == ReaderMode::Plugin, "\u{f1d8}")
            .on_hover_text("Plugin mode")
            .clicked()
    {
        app.mode = if app.mode == ReaderMode::Plugin {
            if has_comic {
                ReaderMode::ImageView
            } else {
                ReaderMode::Home
            }
        } else {
            ReaderMode::Plugin
        };
    }
}

pub(crate) fn ui_image_adjustments(app: &mut CBZViewerApp, ui: &mut Ui) -> egui::Response {
    let previous = app.config.image_adjustments;
    let mut adjustments = previous;
    let response = adjustment_menu(ui, &mut adjustments)
        .response
        .on_hover_text("Image adjustments");
    if adjustments != previous {
        app.config.image_adjustments = adjustments;
        if let Err(error) = app.config.save() {
            app.config.image_adjustments = previous;
            if let Ok(mut logger) = app.ui_logger.lock() {
                logger.error(format!("Failed to save settings: {error}"), None);
            }
        }
    }
    response
}

fn adjustment_menu(
    ui: &mut Ui,
    adjustments: &mut crate::config::ImageAdjustments,
) -> egui::InnerResponse<
    Option<(
        egui::Response,
        egui::Response,
        [egui::Response; 6],
        egui::Response,
    )>,
> {
    let (response, inner) = egui::menu::MenuButton::new(
        egui::RichText::new("\u{f1de}").family(egui::FontFamily::Name("FontAwesome".into())),
    )
    .config(
        egui::containers::menu::MenuConfig::default()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
    .ui(ui, |ui| {
        let max_height = (ui.ctx().content_rect().height() - 70.0).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(max_height)
            .show(ui, |ui| {
                ui.label("Reading view only; GIFs and animations are unchanged.");
                ui_adjustment_options(ui, adjustments)
            })
            .inner
    });
    egui::InnerResponse::new(inner.map(|content| content.inner), response)
}

fn ui_adjustment_options(
    ui: &mut Ui,
    adjustments: &mut crate::config::ImageAdjustments,
) -> (
    egui::Response,
    egui::Response,
    [egui::Response; 6],
    egui::Response,
) {
    let auto = ui
        .horizontal(|ui| {
            ui.label(
                egui::RichText::new("\u{f0d0}")
                    .family(egui::FontFamily::Name("FontAwesome".into())),
            );
            ui.checkbox(&mut adjustments.auto_color, "Automatic color correction")
                .on_hover_text("Automatically improve contrast and boost color saturation.")
        })
        .inner;
    let invert = ui
        .horizontal(|ui| {
            ui.label(
                egui::RichText::new("\u{f042}")
                    .family(egui::FontFamily::Name("FontAwesome".into())),
            );
            ui.checkbox(&mut adjustments.invert, "Invert colors")
        })
        .inner;
    ui.separator();
    let sliders = [
        ui.add(egui::Slider::new(&mut adjustments.brightness, -100..=100).text("Brightness"))
            .on_hover_text("Darken or brighten the page."),
        ui.add(egui::Slider::new(&mut adjustments.contrast, -100..=100).text("Contrast"))
            .on_hover_text("Reduce or increase contrast."),
        ui.add(egui::Slider::new(&mut adjustments.saturation, -100..=100).text("Saturation"))
            .on_hover_text("Reduce or increase color intensity."),
        ui.add(egui::Slider::new(&mut adjustments.gamma, -100..=100).text("Gamma"))
            .on_hover_text("Adjust midtone brightness while keeping black and white fixed."),
        ui.add(egui::Slider::new(&mut adjustments.warmth, -100..=100).text("White balance"))
            .on_hover_text("Shift colors toward blue (cool) or red (warm)."),
        ui.add(egui::Slider::new(&mut adjustments.sharpening, 0..=100).text("Sharpening"))
            .on_hover_text("Increase local edge contrast."),
    ];
    let reset = ui.button("Reset image adjustments");
    if reset.clicked() {
        *adjustments = crate::config::ImageAdjustments::default();
    }
    (auto, invert, sliders, reset)
}

fn ui_view_controls(app: &mut CBZViewerApp, ui: &mut Ui) -> (egui::Response, egui::Response) {
    let has_comic = app.archive_path.is_some();
    let (view_icon, view_hint, target_mode) = view_toggle(app.mode, app.last_view_was_grid);
    let view = ui
        .add_enabled(
            has_comic,
            egui::Button::new(view_icon).selected(view_is_selected(app.mode)),
        )
        .on_hover_text(view_hint);
    if view.clicked() {
        app.mode = target_mode;
        app.remember_reader_view();
    }
    let editor = ui
        .add_enabled(
            has_comic,
            egui::Button::new("\u{f044}").selected(app.mode == ReaderMode::ComicEditor),
        )
        .on_hover_text("Edit comic");
    if editor.clicked() {
        app.mode = ReaderMode::ComicEditor;
    }
    (view, editor)
}

pub(crate) fn set_double_page_mode(app: &mut CBZViewerApp, enabled: bool) {
    if app.image_view_mode.double_page_mode == enabled {
        return;
    }

    app.image_view_mode.double_page_mode = enabled;
    if enabled {
        app.current_page = app.image_view_mode.spread_start(app.current_page);
    }
    app.image_view_mode.on_page_changed();
}

pub(crate) fn set_reading_direction(app: &mut CBZViewerApp, right_to_left: bool) {
    if app.image_view_mode.right_to_left == right_to_left {
        return;
    }
    app.image_view_mode.right_to_left = right_to_left;
}

#[cfg(test)]
mod tests {
    use super::{
        adjustment_menu, set_reading_direction, ui_view_controls, view_is_selected, view_toggle,
    };
    use crate::{CBZViewerApp, modes::ReaderMode};

    #[test]
    fn image_adjustment_dropdown_opens_and_toggles_both_options() {
        let ctx = egui::Context::default();
        crate::ui::fonts::setup_fonts(&ctx, None).unwrap();
        let mut adjustments = crate::config::ImageAdjustments::default();
        let mut menu_rect = egui::Rect::NOTHING;
        let mut options = None;
        let mut frame = |adjustments: &mut crate::config::ImageAdjustments, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let result = adjustment_menu(ui, adjustments);
                    menu_rect = result.response.rect;
                    options = result.inner.map(|(auto, invert, sliders, reset)| {
                        (
                            auto.rect,
                            invert.rect,
                            sliders.map(|response| response.rect),
                            reset.rect,
                        )
                    });
                    ui.ctx().fonts_mut(|fonts| {
                        let font =
                            egui::FontId::new(14.0, egui::FontFamily::Name("FontAwesome".into()));
                        for icon in ['\u{f1de}', '\u{f0d0}', '\u{f042}'] {
                            assert!(fonts.has_glyph(&font, icon));
                        }
                    });
                },
            )
            .drop_without_applying_deltas();
            (menu_rect, options)
        };
        let events = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let (menu, options) = frame(&mut adjustments, Vec::new());
        assert!(options.is_none());
        frame(&mut adjustments, events(menu.center(), true));
        frame(&mut adjustments, events(menu.center(), false));
        let (_, options) = frame(&mut adjustments, Vec::new());
        let (auto, _, _, _) = options.expect("dropdown opened");
        frame(&mut adjustments, events(auto.center(), true));
        frame(&mut adjustments, events(auto.center(), false));
        assert!(adjustments.auto_color);
        let (_, options) = frame(&mut adjustments, Vec::new());
        let (_, invert, _, _) = options.expect("dropdown remains open");
        frame(&mut adjustments, events(invert.center(), true));
        frame(&mut adjustments, events(invert.center(), false));
        assert!(adjustments.invert);
        for index in 0..6 {
            let (_, options) = frame(&mut adjustments, Vec::new());
            let (_, _, sliders, _) = options.expect("dropdown remains open");
            let slider = sliders[index];
            let slider_pos = egui::pos2(slider.left() + 80.0, slider.center().y);
            frame(&mut adjustments, events(slider_pos, true));
            frame(&mut adjustments, events(slider_pos, false));
        }
        assert_ne!(adjustments.brightness, 0);
        assert_ne!(adjustments.contrast, 0);
        assert_ne!(adjustments.saturation, 0);
        assert_ne!(adjustments.gamma, 0);
        assert_ne!(adjustments.warmth, 0);
        assert_ne!(adjustments.sharpening, 0);
        let (_, options) = frame(&mut adjustments, Vec::new());
        let (_, _, _, reset) = options.expect("dropdown remains open");
        frame(&mut adjustments, events(reset.center(), true));
        frame(&mut adjustments, events(reset.center(), false));
        assert_eq!(adjustments, crate::config::ImageAdjustments::default());
    }

    #[test]
    fn view_button_is_selected_only_in_reader_views() {
        for mode in [ReaderMode::ImageView, ReaderMode::ThumbnailGrid] {
            assert!(view_is_selected(mode));
        }
        for mode in [
            ReaderMode::Home,
            ReaderMode::FolderBrowser,
            ReaderMode::ComicEditor,
            ReaderMode::Settings,
        ] {
            assert!(!view_is_selected(mode));
        }
    }

    #[test]
    fn view_button_shows_current_mode_and_toggles_between_views() {
        assert_eq!(
            view_toggle(ReaderMode::ImageView, false),
            (
                "\u{f03e}",
                "Switch to thumbnail grid",
                ReaderMode::ThumbnailGrid
            )
        );
        assert_eq!(
            view_toggle(ReaderMode::ThumbnailGrid, true),
            ("\u{f009}", "Switch to image view", ReaderMode::ImageView)
        );
        for mode in [
            ReaderMode::Home,
            ReaderMode::FolderBrowser,
            ReaderMode::ComicEditor,
            ReaderMode::Settings,
        ] {
            assert_eq!(view_toggle(mode, false).2, ReaderMode::ImageView);
            assert_eq!(view_toggle(mode, true).2, ReaderMode::ThumbnailGrid);
        }
    }

    #[test]
    fn view_and_editor_buttons_work_and_keep_the_requested_order() {
        let ctx = egui::Context::default();
        let mut app = CBZViewerApp::default();
        app.archive_path = Some("comic.cbz".into());
        app.mode = ReaderMode::ImageView;
        let view_rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let editor_rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let frame = |app: &mut CBZViewerApp, events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 100.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (view, editor) = ui_view_controls(app, ui);
                            view_rect.set(view.rect);
                            editor_rect.set(editor.rect);
                        });
                    });
                },
            )
            .drop_without_applying_deltas();
        };
        let click_events = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        frame(&mut app, Vec::new());
        assert!(editor_rect.get().right() < view_rect.get().left());
        let pos = view_rect.get().center();
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::ImageView);
        let pos = editor_rect.get().center();
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::ComicEditor);
        let pos = view_rect.get().center();
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::ImageView);
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        for mode in [
            ReaderMode::ComicEditor,
            ReaderMode::FolderBrowser,
            ReaderMode::Home,
            ReaderMode::Settings,
        ] {
            app.mode = mode;
            frame(&mut app, click_events(pos, true));
            frame(&mut app, click_events(pos, false));
            assert_eq!(app.mode, ReaderMode::ThumbnailGrid);
        }
        app.archive_path = None;
        app.mode = ReaderMode::Home;
        frame(&mut app, click_events(pos, true));
        frame(&mut app, click_events(pos, false));
        assert_eq!(app.mode, ReaderMode::Home);
    }

    #[test]
    fn manual_reading_direction_does_not_change_the_default_preference() {
        let mut app = CBZViewerApp::default();
        app.config.right_to_left = false;

        set_reading_direction(&mut app, true);

        assert!(app.image_view_mode.right_to_left);
        assert!(!app.config.right_to_left);
    }
}
