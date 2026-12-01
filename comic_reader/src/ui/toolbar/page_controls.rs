//! Page selection, stepping, and zoom controls.

use crate::{modes::ReaderMode, prelude::*};

pub fn ui_goto_page(app: &mut CBZViewerApp, ui: &mut Ui) {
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
    let image_view = &mut app.image_view_mode;
    ui.add(egui::Slider::new(&mut image_view.zoom, 0.05..=10.0));
    if ui.button("Reset Zoom").clicked() {
        image_view.zoom = 1.0;
        image_view.pan_offset = Vec2::ZERO;
        image_view.has_initialised_zoom = false;
        image_view.texture_cache.clear();
    }
}

pub fn ui_page_nav(app: &mut CBZViewerApp, ui: &mut Ui, total_pages: usize) {
    if ui.button("\u{f061}").clicked() {
        app.goto_next_page();
    }
    if ui.button("\u{f060}").clicked() {
        app.goto_prev_page();
    }
    ui.label(page_number_label(
        app.current_page,
        total_pages,
        app.image_view_mode
            .paired_page(app.current_page, total_pages),
    ));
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
