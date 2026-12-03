//! Top-level toolbar composed from file, navigation, and page-control menus.

mod feedback;
mod menus;
mod navigation;
mod page_controls;

pub use feedback::ui_log_msg;
pub use menus::{ui_file, ui_help, ui_tools, ui_view};
pub use navigation::ui_navigation;
pub(crate) use navigation::{set_double_page_mode, set_reading_direction, ui_image_adjustments};
pub use page_controls::{ui_goto_page, ui_page_nav, ui_zoom_slider};
