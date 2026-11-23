//! Page selection, stepping, and zoom controls.

use crate::{modes::ReaderMode, prelude::*};

pub fn ui_goto_page(app: &mut CBZViewerApp, ui: &mut Ui) {
    let char_width = ui.fonts(|f| {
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
        app.image_view_mode.double_page_mode,
        app.image_view_mode.spread_alignment,
    ));
}

fn page_number_label(
    current_page: usize,
    total_pages: usize,
    dual_page_mode: bool,
    spread_alignment: SpreadAlignment,
) -> String {
    let next_page = current_page + 1;
    if dual_page_mode && spread_alignment.is_spread_start(current_page) && next_page < total_pages {
        format!("{}-{}/{}", current_page + 1, next_page + 1, total_pages)
    } else {
        format!("{}/{}", current_page + 1, total_pages)
    }
}

#[cfg(test)]
mod tests {
    use super::page_number_label;
    use crate::prelude::SpreadAlignment;

    #[test]
    fn dual_page_number_label_shows_the_current_spread() {
        assert_eq!(
            page_number_label(0, 10, true, SpreadAlignment::Pages1And2),
            "1-2/10"
        );
        assert_eq!(
            page_number_label(1, 10, true, SpreadAlignment::Pages2And3),
            "2-3/10"
        );
        assert_eq!(
            page_number_label(0, 10, false, SpreadAlignment::Pages1And2),
            "1/10"
        );
        assert_eq!(
            page_number_label(9, 10, true, SpreadAlignment::Pages1And2),
            "10/10"
        );
    }
}
