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
        #[serde(try_from = "ControlsWire")]
        pub struct Controls {
            $( $field: Binding, )+
        }

        #[derive(Deserialize)]
        struct ControlsWire {
            $( $field: Option<Binding>, )+
        }

        impl TryFrom<ControlsWire> for Controls {
            type Error = String;

            fn try_from(wire: ControlsWire) -> Result<Self, Self::Error> {
                let needs_reset_binding = wire.reset_zoom.is_none();
                let missing_comic_controls = [
                    (ControlAction::SaveComic, wire.save_comic.is_none()),
                    (ControlAction::MoveComic, wire.move_comic.is_none()),
                    (ControlAction::BookmarkComic, wire.bookmark_comic.is_none()),
                ];
                let missing_image_controls = [
                    (ControlAction::ImageZoomIn, wire.image_zoom_in.is_none()),
                    (ControlAction::ImageZoomOut, wire.image_zoom_out.is_none()),
                    (ControlAction::PanUp, wire.pan_up.is_none()),
                    (ControlAction::PanLeft, wire.pan_left.is_none()),
                    (ControlAction::PanDown, wire.pan_down.is_none()),
                    (ControlAction::PanRight, wire.pan_right.is_none()),
                ];
                let mut controls = Self::default();
                $( if let Some(binding) = wire.$field { controls.$field = binding; } )+
                if wire.editor.is_none() {
                    if ![Key::G, Key::O, Key::T, Key::Y, Key::U, Key::I, Key::P, Key::Q, Key::R, Key::Z, Key::X, Key::C, Key::V, Key::B, Key::N, Key::M]
                        .into_iter().any(|key| controls.assign(ControlAction::Editor, key, Modifiers::NONE).is_ok())
                    {
                        return Err("No available default shortcut for opening the comic editor.".into());
                    }
                } else if wire.pan_right.is_none()
                    && wire.editor == Some(Binding::new(Key::D, Modifiers::NONE))
                {
                    let _ = controls.assign(ControlAction::Editor, Key::G, Modifiers::NONE);
                }
                if needs_reset_binding {
                    let candidates = [
                        Key::Space, Key::R, Key::Z, Key::X, Key::C, Key::V,
                        Key::B, Key::N, Key::M, Key::P, Key::Q, Key::W,
                    ];
                    if !candidates.into_iter().any(|key| {
                        controls.assign(ControlAction::ResetZoom, key, Modifiers::NONE).is_ok()
                    }) {
                        return Err("No available default shortcut for resetting image zoom.".into());
                    }
                }
                for (action, missing) in missing_image_controls {
                    if missing {
                        let default = Self::default().binding(action);
                        let candidates = [
                            default.key, Key::R, Key::Z, Key::X, Key::C, Key::V,
                            Key::B, Key::N, Key::M, Key::P, Key::Q, Key::U,
                            Key::I, Key::O, Key::T, Key::Y, Key::L,
                        ];
                        if !candidates.into_iter().any(|key| {
                            controls.assign(action, key, Modifiers::NONE).is_ok()
                        }) {
                            return Err(format!("No available default shortcut for {}.", action.label()));
                        }
                        for (action, missing) in missing_comic_controls {
                            if missing {
                                let default = Self::default().binding(action);
                                let candidates = [default.key, Key::M, Key::S, Key::E, Key::O, Key::P, Key::R, Key::T, Key::U, Key::Y, Key::Z];
                                if !candidates.into_iter().any(|key| {
                                    controls.assign(action, key, CTRL_SHIFT).is_ok()
                                }) {
                                    return Err(format!("No available default shortcut for {}.", action.label()));
                                }
                            }
                        }
                    }
                }
                Ok(controls)
            }
        }

        impl Default for Controls {
            fn default() -> Self {
                Self {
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
const CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    shift: true,
    ..Modifiers::NONE
};

control_actions! {
    Left => left, "Navigate left", ArrowLeft, Modifiers::NONE, ALL;
    Right => right, "Navigate right", ArrowRight, Modifiers::NONE, ALL;
    Up => up, "Navigate up", ArrowUp, Modifiers::NONE, HOME | FOLDER | GRID | EDITOR;
    Down => down, "Navigate down", ArrowDown, Modifiers::NONE, HOME | FOLDER | GRID | EDITOR;
    Select => select, "Open selected item", Enter, Modifiers::NONE, HOME | FOLDER | GRID | EDITOR;
    Back => back, "Back / close inspection", Escape, Modifiers::NONE, FOLDER | IMAGE | GRID;
    ToggleGrid => toggle_grid, "Return from thumbnail grid", Space, Modifiers::NONE, GRID;
    ResetZoom => reset_zoom, "Reset image zoom and position", Space, Modifiers::NONE, IMAGE;
    ParentFolder => parent_folder, "Parent folder", Backspace, Modifiers::NONE, FOLDER;
    DeletePage => delete_page, "Delete selected page", Delete, Modifiers::NONE, EDITOR;
    Home => home, "Go to Home", H, Modifiers::NONE, ALL;
    Browse => browse, "Browse folders", F, Modifiers::NONE, ALL;
    Reader => reader, "Open image view", J, Modifiers::NONE, ALL;
    Editor => editor, "Open comic editor", G, Modifiers::NONE, ALL;
    Thumbnails => thumbnails, "Open thumbnail grid", K, Modifiers::NONE, ALL;
    DualPage => dual_page, "Toggle dual-page layout", Semicolon, Modifiers::NONE, ALL;
    SavePage => save_page, "Save", S, Modifiers::CTRL, ALL;
    SaveComic => save_comic, "Export comic", S, CTRL_SHIFT, ALL;
    MoveComic => move_comic, "Move comic", M, CTRL_SHIFT, ALL;
    BookmarkComic => bookmark_comic, "Bookmark current comic", B, Modifiers { ctrl: true, ..Modifiers::NONE }, ALL;
    ZoomIn => zoom_in, "Zoom grid in", Equals, Modifiers::NONE, HOME | FOLDER | GRID;
    ZoomOut => zoom_out, "Zoom grid out", Minus, Modifiers::NONE, HOME | FOLDER | GRID;
    ImageZoomIn => image_zoom_in, "Zoom image in", Equals, Modifiers::NONE, IMAGE;
    ImageZoomOut => image_zoom_out, "Zoom image out", Minus, Modifiers::NONE, IMAGE;
    PanUp => pan_up, "Move around image up", W, Modifiers::NONE, IMAGE;
    PanLeft => pan_left, "Move around image left", A, Modifiers::NONE, IMAGE;
    PanDown => pan_down, "Move around image down", S, Modifiers::NONE, IMAGE;
    PanRight => pan_right, "Move around image right", D, Modifiers::NONE, IMAGE;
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
                && bindings_overlap(*other, self.binding(*other), action, binding)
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
                binding.matches(*key, *modifiers)
                    || (has_plus_alias(action, binding)
                        && *key == Key::Plus
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.mac_cmd
                        && !modifiers.command)
            })
        })
    }

    pub(crate) fn held(&self, ctx: &Context, action: ControlAction) -> bool {
        let binding = self.binding(action);
        ctx.input(|input| {
            input.key_down(binding.key) && input.modifiers.matches_exact(binding.modifiers)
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

fn has_plus_alias(action: ControlAction, binding: Binding) -> bool {
    matches!(action, ControlAction::ZoomIn | ControlAction::ImageZoomIn)
        && binding == Binding::new(Key::Equals, Modifiers::NONE)
}

fn bindings_overlap(a: ControlAction, first: Binding, b: ControlAction, second: Binding) -> bool {
    (first.key == second.key
        && first.modifiers.matches_exact(second.modifiers)
        && second.modifiers.matches_exact(first.modifiers))
        || (has_plus_alias(a, first)
            && second.key == Key::Plus
            && !second.modifiers.ctrl
            && !second.modifiers.alt
            && !second.modifiers.mac_cmd
            && !second.modifiers.command)
        || (has_plus_alias(b, second)
            && first.key == Key::Plus
            && !first.modifiers.ctrl
            && !first.modifiers.alt
            && !first.modifiers.mac_cmd
            && !first.modifiers.command)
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

pub(crate) fn held(ctx: &Context, action: ControlAction) -> bool {
    let controls = ctx
        .data(|data| data.get_temp::<Controls>(egui::Id::unique(CONTROLS_ID)))
        .unwrap_or_default();
    controls.held(ctx, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requested_default_bindings_are_set() {
        let controls = Controls::default();
        for (action, key, modifiers) in [
            (ControlAction::Home, Key::H, Modifiers::NONE),
            (ControlAction::Browse, Key::F, Modifiers::NONE),
            (ControlAction::Reader, Key::J, Modifiers::NONE),
            (ControlAction::Editor, Key::G, Modifiers::NONE),
            (ControlAction::Thumbnails, Key::K, Modifiers::NONE),
            (ControlAction::DualPage, Key::Semicolon, Modifiers::NONE),
            (ControlAction::SavePage, Key::S, Modifiers::CTRL),
            (ControlAction::SaveComic, Key::S, CTRL_SHIFT),
            (ControlAction::MoveComic, Key::M, CTRL_SHIFT),
            (
                ControlAction::BookmarkComic,
                Key::B,
                Modifiers {
                    ctrl: true,
                    ..Modifiers::NONE
                },
            ),
        ] {
            assert_eq!(controls.binding(action), Binding::new(key, modifiers));
            with_key(key, modifiers, |ctx| assert!(controls.pressed(ctx, action)));
        }
    }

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
    fn new_mode_bindings_default_for_existing_configs_without_resetting_other_keys() {
        let config: crate::config::AppConfig = toml::from_str(
            "[controls]\nvim_navigation = true\nbrowse = { key = 'F', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\nreader = { key = 'J', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }",
        )
        .unwrap();
        assert_eq!(config.controls.binding(ControlAction::Editor).key, Key::G);
        assert_eq!(
            config.controls.binding(ControlAction::Thumbnails).key,
            Key::K
        );
        assert_eq!(config.controls.binding(ControlAction::Browse).key, Key::F);
        assert_eq!(config.controls.binding(ControlAction::Reader).key, Key::J);
        with_key(Key::K, Modifiers::NONE, |ctx| {
            assert!(config.controls.pressed(ctx, ControlAction::Thumbnails));
            assert!(!config.controls.pressed(ctx, ControlAction::Up));
        });
        with_key(Key::H, Modifiers::NONE, |ctx| {
            assert!(config.controls.pressed(ctx, ControlAction::Home));
            assert!(!config.controls.pressed(ctx, ControlAction::Left));
        });
        with_key(Key::L, Modifiers::NONE, |ctx| {
            assert!(!config.controls.pressed(ctx, ControlAction::Right));
        });
        let serialized = toml::to_string(&config).unwrap();
        assert!(!serialized.contains("vim_navigation"));
        let restored: crate::config::AppConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(restored.controls, config.controls);
    }

    #[test]
    fn remapped_keys_round_trip_and_replace_defaults() {
        let mut config = crate::config::AppConfig::default();
        config
            .controls
            .assign(ControlAction::Left, Key::A, Modifiers::ALT)
            .unwrap();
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
    fn reset_zoom_defaults_for_older_settings_and_preserves_grid_binding() {
        let config: crate::config::AppConfig = toml::from_str(
            "[controls]\ntoggle_grid = { key = 'G', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }",
        )
        .unwrap();
        assert_eq!(
            config.controls.binding(ControlAction::ResetZoom).key,
            Key::Space
        );
        assert_eq!(
            config.controls.binding(ControlAction::ToggleGrid).key,
            Key::G
        );
        let restored: crate::config::AppConfig =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.controls, config.controls);
        let mut controls = config.controls;
        controls
            .assign(ControlAction::ResetZoom, Key::G, Modifiers::NONE)
            .unwrap();
        assert!(
            controls
                .assign(ControlAction::ResetZoom, Key::K, Modifiers::NONE)
                .is_err()
        );
    }

    #[test]
    fn older_settings_with_space_already_assigned_keep_their_bindings() {
        let config: crate::config::AppConfig = toml::from_str(
            "[controls]\ntoggle_grid = { key = 'G', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\nleft = { key = 'Space', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }",
        )
        .unwrap();
        assert_eq!(config.controls.binding(ControlAction::Left).key, Key::Space);
        assert_eq!(
            config.controls.binding(ControlAction::ToggleGrid).key,
            Key::G
        );
        assert_eq!(
            config.controls.binding(ControlAction::ResetZoom).key,
            Key::R
        );
        let restored: crate::config::AppConfig =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.controls, config.controls);
    }

    #[test]
    fn directional_keys_can_be_remapped_to_hjkl() {
        let mut controls = Controls::default();
        controls
            .assign(ControlAction::Editor, Key::O, Modifiers::NONE)
            .unwrap();
        controls
            .assign(ControlAction::Home, Key::P, Modifiers::NONE)
            .unwrap();
        controls
            .assign(ControlAction::Thumbnails, Key::G, Modifiers::NONE)
            .unwrap();
        controls
            .assign(ControlAction::Reader, Key::Y, Modifiers::NONE)
            .unwrap();
        for (key, action) in [
            (Key::H, ControlAction::Left),
            (Key::J, ControlAction::Down),
            (Key::K, ControlAction::Up),
            (Key::L, ControlAction::Right),
        ] {
            controls.assign(action, key, Modifiers::NONE).unwrap();
            with_key(key, Modifiers::NONE, |ctx| {
                assert!(controls.pressed(ctx, action));
            });
        }
        with_key(Key::ArrowLeft, Modifiers::NONE, |ctx| {
            assert!(!controls.pressed(ctx, ControlAction::Left));
        });
    }

    #[test]
    fn image_controls_default_and_plus_alias_are_independently_remappable() {
        let mut controls = Controls::default();
        for (action, key) in [
            (ControlAction::ImageZoomIn, Key::Equals),
            (ControlAction::ImageZoomOut, Key::Minus),
            (ControlAction::PanUp, Key::W),
            (ControlAction::PanLeft, Key::A),
            (ControlAction::PanDown, Key::S),
            (ControlAction::PanRight, Key::D),
        ] {
            assert_eq!(controls.binding(action), Binding::new(key, Modifiers::NONE));
        }
        with_key(Key::Plus, Modifiers::SHIFT, |ctx| {
            assert!(controls.pressed(ctx, ControlAction::ImageZoomIn));
        });
        assert!(
            controls
                .assign(ControlAction::PanUp, Key::Plus, Modifiers::SHIFT)
                .is_err()
        );
        controls
            .assign(ControlAction::ImageZoomIn, Key::U, Modifiers::NONE)
            .unwrap();
        with_key(Key::U, Modifiers::NONE, |ctx| {
            assert!(controls.pressed(ctx, ControlAction::ImageZoomIn));
            assert!(!controls.pressed(ctx, ControlAction::ZoomIn));
        });
        with_key(Key::Plus, Modifiers::SHIFT, |ctx| {
            assert!(!controls.pressed(ctx, ControlAction::ImageZoomIn));
            assert!(controls.pressed(ctx, ControlAction::ZoomIn));
        });
    }

    #[test]
    fn old_editor_default_migrates_when_available_and_preserves_other_shortcuts() {
        let config: crate::config::AppConfig = toml::from_str(
                "[controls]\neditor = { key = 'D', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\n",
            ).unwrap();
        assert_eq!(config.controls.binding(ControlAction::Editor).key, Key::G);
        assert_eq!(config.controls.binding(ControlAction::PanRight).key, Key::D);
        let restored: crate::config::AppConfig =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.controls, config.controls);

        let config: crate::config::AppConfig = toml::from_str(
                "[controls]\neditor = { key = 'D', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\nhome = { key = 'G', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\n",
            ).unwrap();
        assert_eq!(config.controls.binding(ControlAction::Editor).key, Key::D);
        assert_eq!(config.controls.binding(ControlAction::Home).key, Key::G);
        assert_ne!(config.controls.binding(ControlAction::PanRight).key, Key::D);

        let config: crate::config::AppConfig = toml::from_str(
                "[controls]\neditor = { key = 'T', modifiers = { alt = false, ctrl = false, shift = false, mac_cmd = false, command = false } }\n",
            ).unwrap();
        assert_eq!(config.controls.binding(ControlAction::Editor).key, Key::T);

        let mut controls = Controls::default();
        controls
            .assign(ControlAction::PanRight, Key::R, Modifiers::NONE)
            .unwrap();
        controls
            .assign(ControlAction::Editor, Key::D, Modifiers::NONE)
            .unwrap();
        let serialized = toml::to_string(&controls).unwrap();
        let restored: Controls = toml::from_str(&serialized).unwrap();
        assert_eq!(restored, controls);
    }
    #[test]
    fn new_comic_shortcuts_preserve_conflicting_existing_bindings() {
        let config: crate::config::AppConfig = toml::from_str(
            "[controls]\nhome = { key = 'S', modifiers = { alt = false, ctrl = true, shift = true, mac_cmd = false, command = false } }\n",
        )
        .unwrap();
        assert_eq!(
            config.controls.binding(ControlAction::Home),
            Binding::new(Key::S, CTRL_SHIFT)
        );
        assert_ne!(
            config.controls.binding(ControlAction::SaveComic),
            Binding::new(Key::S, CTRL_SHIFT)
        );
        assert_ne!(
            config.controls.binding(ControlAction::SaveComic),
            config.controls.binding(ControlAction::MoveComic)
        );
        let restored: crate::config::AppConfig =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.controls, config.controls);
    }

    #[test]
    fn conflicting_shortcuts_are_rejected_only_when_contexts_overlap() {
        let mut controls = Controls::default();
        assert!(
            controls
                .assign(ControlAction::Left, Key::F, Modifiers::NONE)
                .is_err()
        );
        assert_eq!(controls.binding(ControlAction::Left).key, Key::ArrowLeft);
        assert!(
            controls
                .assign(ControlAction::DeletePage, Key::Enter, Modifiers::NONE)
                .is_err()
        );
        controls
            .assign(ControlAction::DeletePage, Key::Escape, Modifiers::NONE)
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
