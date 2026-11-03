//! Top-level toolbar composed from file, navigation, and page-control menus.

mod feedback;
mod menus;
mod navigation;
mod page_controls;

pub use feedback::ui_log_msg;
pub use menus::{ui_debug, ui_edit, ui_file};
pub use navigation::ui_navigation;
pub use page_controls::{ui_goto_page, ui_page_nav, ui_zoom_slider};
