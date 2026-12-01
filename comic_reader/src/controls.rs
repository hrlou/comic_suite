//! Persisted keyboard bindings shared by the reader modes.

use egui::{Context, Event, Key, Modifiers};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    key: Key,
    modifiers: Modifiers,
}

impl Binding {
    const fn new(key: Key, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    fn matches(self, key: Key, modifiers: Modifiers) -> bool {
        self.key == key && modifiers.matches_exact(self.modifiers)
    }

    pub(crate) fn label(self, ctx: &Context) -> String {
        ctx.format_shortcut(&egui::KeyboardShortcut::new(self.modifiers, self.key))
    }

    pub(crate) fn has_command_modifier(self) -> bool {
        self.modifiers.ctrl || self.modifiers.alt || self.modifiers.command
    }
}

macro_rules! control_actions {
    ($( $variant:ident => $field:ident, $label:literal, $key:ident, $modifiers:expr, $scope:expr; )+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum ControlAction { $( $variant, )+ }

        impl ControlAction {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)+];
            pub(crate) fn label(self) -> &'static str {
                match self { $(Self::$variant => $label,)+ }
            }
            fn scope(self) -> u8 {
                match self { $(Self::$variant => $scope,)+ }
            }
        }

        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Controls {
            pub(crate) vim_navigation: bool,
            $( $field: Binding, )+
        }

        impl Default for Controls {
            fn default() -> Self {
                Self {
                    vim_navigation: false,
                    $( $field: Binding::new(Key::$key, $modifiers), )+
                }
            }
        }

        impl Controls {
            pub(crate) fn binding(&self, action: ControlAction) -> Binding {
                match action { $(ControlAction::$variant => self.$field,)+ }
            }
            fn set_binding(&mut self, action: ControlAction, binding: Binding) {
                match action { $(ControlAction::$variant => self.$field = binding,)+ }
            }
        }
    };
}

const HOME: u8 = 1;
const FOLDER: u8 = 2;
const IMAGE: u8 = 4;
const GRID: u8 = 8;
const EDITOR: u8 = 16;
const ALL: u8 = HOME | FOLDER | IMAGE | GRID | EDITOR;

control_actions! {
    Left => left, "Navigate left", ArrowLeft, Modifiers::NONE, ALL;
    Right => right, "Navigate right", ArrowRight, Modifiers::NONE, ALL;
    Up => up, "Navigate up", ArrowUp, Modifiers::NONE, HOME | FOLDER | GRID | EDITOR;
    Down => down, "Navigate down", ArrowDown, Modifiers::NONE, HOME | FOLDER | GRID | EDITOR;
    Select => select, "Open selected item", Enter, Modifiers::NONE, HOME | FOLDER | GRID;
    Back => back, "Back / close inspection", Escape, Modifiers::NONE, FOLDER | IMAGE | GRID;
    ToggleGrid => toggle_grid, "Toggle thumbnail grid", Space, Modifiers::NONE, IMAGE | GRID;
    ParentFolder => parent_folder, "Parent folder", Backspace, Modifiers::NONE, FOLDER;
    DeletePage => delete_page, "Delete selected page", Delete, Modifiers::NONE, EDITOR;
    Home => home, "Go to Home", H, Modifiers::NONE, ALL;
    Browse => browse, "Browse folders", T, Modifiers::NONE, ALL;
    Reader => reader, "Open image view", Y, Modifiers::NONE, ALL;
    DualPage => dual_page, "Toggle dual-page layout", F, Modifiers::NONE, ALL;
    SavePage => save_page, "Save current page", S, Modifiers::CTRL, ALL;
    ZoomIn => zoom_in, "Zoom grid in", Equals, Modifiers::NONE, HOME | FOLDER | GRID;
    ZoomOut => zoom_out, "Zoom grid out", Minus, Modifiers::NONE, HOME | FOLDER | GRID;
}

impl Controls {
    pub(crate) fn assign(
        &mut self,
        action: ControlAction,
        key: Key,
        modifiers: Modifiers,
    ) -> Result<(), String> {
        let binding = Binding::new(
            key,
            Modifiers {
                command: modifiers.command && !modifiers.ctrl && !modifiers.mac_cmd,
                ..modifiers
            },
        );
        if let Some(other) = ControlAction::ALL.iter().copied().find(|other| {
            *other != action
                && other.scope() & action.scope() != 0
                && self.binding(*other).key == binding.key
                && self
                    .binding(*other)
                    .modifiers
                    .matches_exact(binding.modifiers)
                && binding
                    .modifiers
                    .matches_exact(self.binding(*other).modifiers)
        }) {
            return Err(format!("Already assigned to {}.", other.label()));
        }
        self.set_binding(action, binding);
        Ok(())
    }

    pub(crate) fn pressed(&self, ctx: &Context, action: ControlAction) -> bool {
        let binding = self.binding(action);
        ctx.input(|input| {
            input.events.iter().any(|event| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } = event
                else {
                    return false;
                };
                let vim_action = if self.vim_navigation && modifiers.matches_exact(Modifiers::NONE)
                {
                    match key {
                        Key::H => Some(ControlAction::Left),
                        Key::J => Some(ControlAction::Down),
                        Key::K => Some(ControlAction::Up),
                        Key::L => Some(ControlAction::Right),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(vim_action) = vim_action {
                    return action == vim_action;
                }
                binding.matches(*key, *modifiers)
                    || (action == ControlAction::ZoomIn
                        && binding == Controls::default().zoom_in
                        && *key == Key::Plus
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.mac_cmd)
            })
        })
    }

    pub(crate) fn consume(&self, ctx: &Context, action: ControlAction) -> bool {
        if !self.pressed(ctx, action) {
            return false;
        }
        let binding = self.binding(action);
        ctx.input_mut(|input| input.consume_key(binding.modifiers, binding.key))
    }
}

const CONTROLS_ID: &str = "comic_reader_controls";

pub(crate) fn set_context_controls(ctx: &Context, controls: &Controls) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(CONTROLS_ID), controls.clone()));
}

pub(crate) fn pressed(ctx: &Context, action: ControlAction) -> bool {
    let controls = ctx
        .data(|data| data.get_temp::<Controls>(egui::Id::unique(CONTROLS_ID)))
        .unwrap_or_default();
    controls.pressed(ctx, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_key(key: Key, modifiers: Modifiers, check: impl FnOnce(&Context)) {
        let ctx = Context::default();
        ctx.begin_pass(egui::RawInput {
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        });
        check(&ctx);
        ctx.end_pass().drop_without_applying_deltas();
    }

    #[test]
    fn remapped_keys_round_trip_and_replace_defaults() {
        let mut config = crate::config::AppConfig::default();
        config
            .controls
            .assign(ControlAction::Left, Key::A, Modifiers::ALT)
            .unwrap();
        config.controls.vim_navigation = true;
        let contents = toml::to_string(&config).unwrap();
        let restored: crate::config::AppConfig = toml::from_str(&contents).unwrap();
        assert_eq!(restored.controls, config.controls);
        with_key(Key::A, Modifiers::ALT, |ctx| {
            assert!(restored.controls.pressed(ctx, ControlAction::Left));
        });
        with_key(Key::ArrowLeft, Modifiers::NONE, |ctx| {
            assert!(!restored.controls.pressed(ctx, ControlAction::Left));
        });
    }

    #[test]
    fn vim_keys_navigate_and_override_home_without_modifiers() {
        let mut controls = Controls::default();
        with_key(Key::H, Modifiers::NONE, |ctx| {
            assert!(controls.pressed(ctx, ControlAction::Home));
            assert!(!controls.pressed(ctx, ControlAction::Left));
        });
        controls.vim_navigation = true;
        for (key, action) in [
            (Key::H, ControlAction::Left),
            (Key::J, ControlAction::Down),
            (Key::K, ControlAction::Up),
            (Key::L, ControlAction::Right),
        ] {
            with_key(key, Modifiers::NONE, |ctx| {
                assert!(controls.pressed(ctx, action));
                assert!(!controls.pressed(ctx, ControlAction::Home));
            });
        }
        with_key(Key::ArrowLeft, Modifiers::NONE, |ctx| {
            assert!(controls.pressed(ctx, ControlAction::Left));
        });
    }

    #[test]
    fn conflicting_shortcuts_are_rejected_only_when_contexts_overlap() {
        let mut controls = Controls::default();
        assert!(
            controls
                .assign(ControlAction::Left, Key::T, Modifiers::NONE)
                .is_err()
        );
        assert_eq!(controls.binding(ControlAction::Left).key, Key::ArrowLeft);
        controls
            .assign(ControlAction::DeletePage, Key::Enter, Modifiers::NONE)
            .unwrap();
        let windows_ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        assert!(
            controls
                .assign(ControlAction::Home, Key::S, windows_ctrl)
                .is_err()
        );
    }
}
