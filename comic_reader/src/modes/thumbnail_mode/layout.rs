//! Column sizing and aspect-ratio-preserving thumbnail placement.

pub(super) const GRID_BORDER: f32 = 8.0;
const GRID_EDGE_MARGIN: f32 = 24.0;
const MIN_THUMBNAIL_SIZE: f32 = 140.0;

pub(super) struct GridLayout {
    pub(super) columns: usize,
    pub(super) thumbnail_size: u32,
}

impl GridLayout {
    pub(super) fn new(available_width: f32, zoom: f32) -> Self {
        let min_thumbnail_size = MIN_THUMBNAIL_SIZE * zoom;
        let columns = ((available_width - 2.0 * GRID_EDGE_MARGIN - GRID_BORDER)
            / (min_thumbnail_size + GRID_BORDER))
            .floor()
            .max(1.0) as usize;
        let thumbnail_size =
            ((available_width - (columns as f32 + 1.0) * GRID_BORDER - 2.0 * GRID_EDGE_MARGIN)
                / columns as f32)
                .floor()
                .max(1.0) as u32;

        Self {
            columns,
            thumbnail_size,
        }
    }
}

pub(super) fn fit_thumbnail_rect(
    bounds: egui::Rect,
    width: f32,
    height: f32,
    max_size: f32,
) -> egui::Rect {
    let scale = (max_size / width).min(max_size / height);
    let size = egui::vec2(width * scale, height * scale);
    egui::Rect::from_center_size(bounds.center(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_layout_keeps_at_least_one_column_for_narrow_viewports() {
        let layout = GridLayout::new(1.0, 1.0);
        assert_eq!(layout.columns, 1);
        assert!(layout.thumbnail_size >= 1);
    }

    #[test]
    fn grid_layout_fits_four_default_thumbnails_at_standard_width() {
        let layout = GridLayout::new(720.0, 1.0);
        assert_eq!(layout.columns, 4);
        assert_eq!(layout.thumbnail_size, 158);
    }

    #[test]
    fn thumbnail_fitting_preserves_aspect_ratio_and_centers() {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 200.0));
        let fitted = fit_thumbnail_rect(bounds, 400.0, 200.0, 100.0);
        assert_eq!(fitted.size(), egui::vec2(100.0, 50.0));
        assert_eq!(fitted.center(), bounds.center());
    }
}
