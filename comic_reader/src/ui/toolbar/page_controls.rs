//! Page selection, stepping, and zoom controls.

use crate::{modes::ReaderMode, prelude::*};

pub fn ui_goto_page(app: &mut CBZViewerApp, ui: &mut Ui) {
    ui.label("Go to");
    let char_width = ui.fonts_mut(|f| {
        let font_id = FontId::monospace(ui.style().text_styles[&TextStyle::Monospace].size);
        f.glyph_width(&font_id, '0')
    });
    let desired_width = char_width * 5.0 + 10.0;

    let response = ui.add_sized(
        [desired_width, ui.spacing().interact_size.y],
        TextEdit::singleline(&mut app.page_goto_box)
            .hint_text("###")
            .font(TextStyle::Monospace),
    );
    app.page_goto_box.retain(|c| c.is_ascii_digit());
    app.on_goto_page = ui
        .button("Jump")
        .on_hover_text("Jump to page number")
        .clicked()
        || (response.has_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter)));
    if app.on_goto_page {
        app.mode = ReaderMode::ImageView;
    }
}

pub fn ui_zoom_slider(app: &mut CBZViewerApp, ui: &mut Ui) {
    let zoom_out = app
        .config
        .controls
        .binding(crate::controls::ControlAction::ImageZoomOut)
        .label(ui.ctx());
    let zoom_in = app
        .config
        .controls
        .binding(crate::controls::ControlAction::ImageZoomIn)
        .label(ui.ctx());
    let image_view = &mut app.image_view_mode;
    ui.label("Zoom");
    if ui
        .button("−")
        .on_hover_text(format!("Zoom out ({zoom_out})"))
        .clicked()
    {
        image_view.step_zoom(false);
    }
    if ui
        .add_sized(
            [120.0, ui.spacing().interact_size.y],
            egui::Slider::new(&mut image_view.zoom, 0.05..=10.0).suffix("x"),
        )
        .changed()
    {
        image_view.on_manual_zoom();
    }
    if ui
        .button("+")
        .on_hover_text(format!("Zoom in ({zoom_in})"))
        .clicked()
    {
        image_view.step_zoom(true);
    }
    if ui
        .button("Reset")
        .on_hover_text("Fit and center image")
        .clicked()
    {
        image_view.reset_view();
    }
}

pub fn ui_page_nav(app: &mut CBZViewerApp, ui: &mut Ui, total_pages: usize) {
    if ui
        .add_enabled(app.current_page > 0, egui::Button::new("\u{f060}"))
        .on_hover_text("Previous page")
        .clicked()
    {
        app.goto_prev_page();
    }
    ui.label(page_number_label(
        app.current_page,
        total_pages,
        app.image_view_mode
            .paired_page(app.current_page, total_pages),
    ));
    if ui
        .add_enabled(
            app.next_page_index() < total_pages,
            egui::Button::new("\u{f061}"),
        )
        .on_hover_text("Next page")
        .clicked()
    {
        app.goto_next_page();
    }
}

fn page_number_label(
    current_page: usize,
    total_pages: usize,
    second_page: Option<usize>,
) -> String {
    if let Some(second_page) = second_page {
        format!("{}-{}/{}", current_page + 1, second_page + 1, total_pages)
    } else {
        format!("{}/{}", current_page + 1, total_pages)
    }
}

#[cfg(test)]
mod tests {
    use super::page_number_label;

    #[test]
    fn dual_page_number_label_shows_the_current_spread() {
        assert_eq!(page_number_label(0, 10, Some(1)), "1-2/10");
        assert_eq!(page_number_label(1, 10, Some(2)), "2-3/10");
        assert_eq!(page_number_label(0, 10, None), "1/10");
        assert_eq!(page_number_label(9, 10, None), "10/10");
    }
}
