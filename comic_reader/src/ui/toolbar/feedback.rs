use crate::prelude::*;

pub fn ui_log_msg(ui: &mut Ui, msg: &str, kind: crate::ui::log::UiLogLevel) {
    ui.colored_label(kind.color(), format!("{}: {msg}", kind.as_str()));
}
