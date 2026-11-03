//! Small toolbar feedback rendering helpers.

use crate::prelude::*;

/// Render a UI log message using the color and label for its severity.
pub fn ui_log_msg(ui: &mut Ui, msg: &str, kind: crate::ui::log::UiLogLevel) {
    ui.colored_label(kind.color(), format!("{}: {msg}", kind.as_str()));
}
