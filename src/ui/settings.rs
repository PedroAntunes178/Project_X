//! The settings screen: which mouse button moves, key rebinding and volume sliders.
//!
//! The same content is shown in two places: as a main-menu screen and as an in-run window
//! (from the pause menu). Both contain a [`SettingsPanel`] node; [`refresh_settings_panels`]
//! fills it, and refills it whenever `Settings` change, so the screen always shows the truth.
//!
//! Changing a setting just mutates `Res<Settings>`: the `persistence` module notices the change
//! (Bevy's change detection) and saves it to the active profile.

use bevy::prelude::*;

use crate::core::settings::{AudioSettings, Keybindings, Settings};

use super::names::key_name;
use super::theme;
use super::widgets::{ButtonActivated, ButtonLook, ButtonOptions, UiAction, button_with};

/// A rebindable key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyAction {
    WeaponSpell1,
    WeaponSpell2,
    ArmorSpell1,
    ArmorSpell2,
    Throw,
    QuickSlot(usize),
    Interact,
    Map,
    Inventory,
    Pause,
    BugReport,
}

impl KeyAction {
    pub const ALL: [KeyAction; 14] = [
        KeyAction::WeaponSpell1,
        KeyAction::WeaponSpell2,
        KeyAction::ArmorSpell1,
        KeyAction::ArmorSpell2,
        KeyAction::Throw,
        KeyAction::QuickSlot(0),
        KeyAction::QuickSlot(1),
        KeyAction::QuickSlot(2),
        KeyAction::QuickSlot(3),
        KeyAction::Interact,
        KeyAction::Map,
        KeyAction::Inventory,
        KeyAction::Pause,
        KeyAction::BugReport,
    ];

    pub fn label(self) -> String {
        match self {
            KeyAction::WeaponSpell1 => "Weapon spell 1".into(),
            KeyAction::WeaponSpell2 => "Weapon spell 2".into(),
            KeyAction::ArmorSpell1 => "Armor spell 1".into(),
            KeyAction::ArmorSpell2 => "Armor spell 2".into(),
            KeyAction::Throw => "Throw".into(),
            KeyAction::QuickSlot(i) => format!("Quick slot {}", i + 1),
            KeyAction::Interact => "Interact".into(),
            KeyAction::Map => "Map".into(),
            KeyAction::Inventory => "Inventory".into(),
            KeyAction::Pause => "Pause / close".into(),
            KeyAction::BugReport => "Bug report".into(),
        }
    }

    /// The key bound to this action. An out-of-range quick slot falls back to slot 1's key.
    pub fn key(self, keys: &Keybindings) -> KeyCode {
        match self {
            KeyAction::WeaponSpell1 => keys.weapon_spell_1,
            KeyAction::WeaponSpell2 => keys.weapon_spell_2,
            KeyAction::ArmorSpell1 => keys.armor_spell_1,
            KeyAction::ArmorSpell2 => keys.armor_spell_2,
            KeyAction::Throw => keys.throw,
            KeyAction::QuickSlot(i) => keys.quick_slots[i.min(3)],
            KeyAction::Interact => keys.interact,
            KeyAction::Map => keys.map,
            KeyAction::Inventory => keys.inventory,
            KeyAction::Pause => keys.pause,
            KeyAction::BugReport => keys.bug_report,
        }
    }

    fn key_mut(self, keys: &mut Keybindings) -> &mut KeyCode {
        match self {
            KeyAction::WeaponSpell1 => &mut keys.weapon_spell_1,
            KeyAction::WeaponSpell2 => &mut keys.weapon_spell_2,
            KeyAction::ArmorSpell1 => &mut keys.armor_spell_1,
            KeyAction::ArmorSpell2 => &mut keys.armor_spell_2,
            KeyAction::Throw => &mut keys.throw,
            KeyAction::QuickSlot(i) => &mut keys.quick_slots[i.min(3)],
            KeyAction::Interact => &mut keys.interact,
            KeyAction::Map => &mut keys.map,
            KeyAction::Inventory => &mut keys.inventory,
            KeyAction::Pause => &mut keys.pause,
            KeyAction::BugReport => &mut keys.bug_report,
        }
    }
}

/// Binds `key` to `action`. If another action already used `key`, it gets `action`'s old key,
/// so two actions never share a key.
pub fn rebind(keys: &mut Keybindings, action: KeyAction, key: KeyCode) {
    let old = action.key(keys);
    if let Some(other) = KeyAction::ALL
        .into_iter()
        .find(|other| *other != action && other.key(keys) == key)
    {
        *other.key_mut(keys) = old;
    }
    *action.key_mut(keys) = key;
}

/// A volume slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VolumeChannel {
    Master,
    Music,
    Ambience,
    Effects,
    Ui,
}

impl VolumeChannel {
    pub const ALL: [VolumeChannel; 5] = [
        VolumeChannel::Master,
        VolumeChannel::Music,
        VolumeChannel::Ambience,
        VolumeChannel::Effects,
        VolumeChannel::Ui,
    ];

    fn label(self) -> &'static str {
        match self {
            VolumeChannel::Master => "Master",
            VolumeChannel::Music => "Music",
            VolumeChannel::Ambience => "Ambience",
            VolumeChannel::Effects => "Effects",
            VolumeChannel::Ui => "Interface",
        }
    }

    fn value(self, audio: &AudioSettings) -> f32 {
        match self {
            VolumeChannel::Master => audio.master,
            VolumeChannel::Music => audio.music,
            VolumeChannel::Ambience => audio.ambience,
            VolumeChannel::Effects => audio.effects,
            VolumeChannel::Ui => audio.ui,
        }
    }

    fn value_mut(self, audio: &mut AudioSettings) -> &mut f32 {
        match self {
            VolumeChannel::Master => &mut audio.master,
            VolumeChannel::Music => &mut audio.music,
            VolumeChannel::Ambience => &mut audio.ambience,
            VolumeChannel::Effects => &mut audio.effects,
            VolumeChannel::Ui => &mut audio.ui,
        }
    }
}

/// A volume moved by `steps` tenths, kept in `0.0..=1.0` and rounded to whole tenths.
pub fn stepped_volume(value: f32, steps: i8) -> f32 {
    let value = if value.is_finite() { value } else { 0.0 };
    ((value * 10.0).round() + steps as f32).clamp(0.0, 10.0) / 10.0
}

/// The action waiting for a key press ("Press a key..."), if any.
#[derive(Resource, Debug, Default)]
pub struct Rebinding(pub Option<KeyAction>);

/// A node that shows the settings. [`refresh_settings_panels`] fills it.
#[derive(Component, Debug, Default)]
pub struct SettingsPanel;

/// (Re)builds every settings panel when it appears or when the settings change.
///
/// `Ref<T>` is like `&T` but also tells whether the component was just added or changed.
pub fn refresh_settings_panels(
    mut commands: Commands,
    settings: Res<Settings>,
    rebinding: Res<Rebinding>,
    panels: Query<(Entity, Ref<SettingsPanel>)>,
) {
    let changed = settings.is_changed() || rebinding.is_changed();
    for (entity, panel) in &panels {
        if !(changed || panel.is_added()) {
            continue;
        }
        commands.entity(entity).despawn_related::<Children>();
        commands.entity(entity).with_children(|parent| {
            spawn_settings_content(parent, &settings, rebinding.0);
        });
    }
}

fn spawn_settings_content(
    parent: &mut ChildSpawnerCommands,
    settings: &Settings,
    rebinding: Option<KeyAction>,
) {
    let small = ButtonOptions::default().small();
    parent
        .spawn(theme::row(36.0))
        .insert(Node {
            align_items: AlignItems::FlexStart,
            column_gap: px(36),
            ..default()
        })
        .with_children(|columns| {
            // Left: keys.
            columns.spawn(theme::column(4.0)).with_children(|keys| {
                keys.spawn(theme::heading("Keys"));
                for action in KeyAction::ALL {
                    let waiting = rebinding == Some(action);
                    let label = if waiting {
                        "Press a key...".to_string()
                    } else {
                        key_name(action.key(&settings.keys))
                    };
                    keys.spawn(theme::row(10.0)).with_children(|row| {
                        row.spawn((
                            theme::body(action.label()),
                            Node {
                                width: px(150),
                                ..default()
                            },
                        ));
                        let look = if waiting {
                            ButtonLook::Chosen
                        } else {
                            ButtonLook::Normal
                        };
                        row.spawn(button_with(
                            label,
                            UiAction::Rebind(action),
                            small.look(look).width(120.0),
                        ));
                    });
                }
                keys.spawn(theme::small(
                    "Click a key, then press the new one (Esc cancels).",
                ));
                keys.spawn(button_with("Reset keys", UiAction::ResetKeys, small));
            });

            // Right: mouse and audio.
            columns.spawn(theme::column(4.0)).with_children(|right| {
                right.spawn(theme::heading("Mouse"));
                right.spawn(theme::row(10.0)).with_children(|row| {
                    row.spawn((
                        theme::body("Move with"),
                        Node {
                            width: px(110),
                            ..default()
                        },
                    ));
                    let button_name = match settings.move_button {
                        MouseButton::Right => "Right click",
                        _ => "Left click",
                    };
                    row.spawn(button_with(
                        button_name,
                        UiAction::ToggleMoveButton,
                        small.width(120.0),
                    ));
                });
                // The other button selects; it follows the move button, so it's just a note.
                let select_name = match settings.select_button() {
                    MouseButton::Right => "Right click",
                    _ => "Left click",
                };
                right.spawn(theme::small(format!(
                    "{select_name} selects; {} interacts with the selection.",
                    key_name(settings.keys.interact)
                )));

                right.spawn(theme::heading("Volume"));
                for channel in VolumeChannel::ALL {
                    let value = channel.value(&settings.audio).clamp(0.0, 1.0);
                    right.spawn(theme::row(8.0)).with_children(|row| {
                        row.spawn((
                            theme::body(channel.label()),
                            Node {
                                width: px(110),
                                ..default()
                            },
                        ));
                        row.spawn(button_with("-", UiAction::Volume(channel, -1), small));
                        // The slider bar: a dark track with a gold fill of `value` × width.
                        row.spawn((
                            Node {
                                width: px(140),
                                height: px(10),
                                border_radius: BorderRadius::all(px(4)),
                                ..default()
                            },
                            BackgroundColor(theme::PANEL_INNER),
                            children![(
                                Node {
                                    width: percent(value * 100.0),
                                    height: percent(100),
                                    border_radius: BorderRadius::all(px(4)),
                                    ..default()
                                },
                                BackgroundColor(theme::GOLD),
                            )],
                        ));
                        row.spawn(button_with("+", UiAction::Volume(channel, 1), small));
                        row.spawn((
                            theme::body(format!("{:.0}%", value * 100.0)),
                            Node {
                                width: px(44),
                                ..default()
                            },
                        ));
                    });
                }
            });
        });
}

/// Handles the settings buttons. Only changes `Settings` when something really changes, so
/// persistence doesn't save for nothing.
pub fn handle_settings_actions(
    mut activated: MessageReader<ButtonActivated>,
    mut settings: ResMut<Settings>,
    mut rebinding: ResMut<Rebinding>,
) {
    for ButtonActivated { action, .. } in activated.read() {
        match *action {
            UiAction::ToggleMoveButton => {
                settings.move_button = match settings.move_button {
                    MouseButton::Left => MouseButton::Right,
                    _ => MouseButton::Left,
                };
            }
            UiAction::Rebind(key_action) => {
                // Clicking the waiting button again cancels.
                rebinding.0 = (rebinding.0 != Some(key_action)).then_some(key_action);
            }
            UiAction::ResetKeys => {
                rebinding.0 = None;
                if settings.keys != Keybindings::default() {
                    settings.keys = Keybindings::default();
                }
            }
            UiAction::Volume(channel, steps) => {
                let old = channel.value(&settings.audio);
                let new = stepped_volume(old, steps);
                if new != old {
                    *channel.value_mut(&mut settings.audio) = new;
                }
            }
            _ => {}
        }
    }
}

/// While waiting for a key: the next key press becomes the binding (Esc cancels).
///
/// Runs in `PreUpdate`, right after Bevy reads the keyboard, and clears the key press so no
/// hotkey (map, inventory, pause...) reacts to it this frame.
pub fn capture_rebind(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut rebinding: ResMut<Rebinding>,
    mut settings: ResMut<Settings>,
) {
    let (Some(action), Some(mut keys)) = (rebinding.0, keys) else {
        return;
    };
    let Some(&key) = keys.get_just_pressed().next() else {
        return;
    };
    if key != KeyCode::Escape {
        rebind(&mut settings.keys, action, key);
    }
    rebinding.0 = None;
    keys.clear();
}

/// A one-time notice for the player about their controls, shown as a toast once a run starts
/// (settings load in the main menu, where there are no toasts).
#[derive(Resource, Debug, Default)]
pub struct ControlsNotice(pub Option<String>);

/// Settings files from before the Interact key had the map on Space, which is now Interact:
/// moves the map to M (see `Keybindings::upgrade_old_bindings`) and tells the player once.
///
/// Runs whenever `Settings` change (a profile was loaded). Fixing them changes `Settings` again,
/// so `persistence` saves the fixed file and the notice never shows twice.
pub fn upgrade_old_settings(mut settings: ResMut<Settings>, mut notice: ResMut<ControlsNotice>) {
    // Only take the settings mutably when something must change: `bypass_change_detection`
    // reads without marking them changed (which would make `persistence` save for nothing).
    let mut keys = settings.bypass_change_detection().keys.clone();
    let Some(map_key) = keys.upgrade_old_bindings() else {
        return;
    };
    settings.keys = keys;
    notice.0 = Some(format!(
        "The map moved to {}: {} now interacts",
        key_name(map_key),
        key_name(settings.keys.interact)
    ));
}

/// Leaving a screen with a pending rebind cancels it.
pub fn cancel_rebind_without_panel(
    panels: Query<(), With<SettingsPanel>>,
    mut rebinding: ResMut<Rebinding>,
) {
    if rebinding.0.is_some() && panels.is_empty() {
        rebinding.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebinding_swaps_conflicting_keys() {
        let mut keys = Keybindings::default();
        // Inventory (I) onto Q: weapon spell 1 gets I.
        rebind(&mut keys, KeyAction::Inventory, KeyCode::KeyQ);
        assert_eq!(keys.inventory, KeyCode::KeyQ);
        assert_eq!(keys.weapon_spell_1, KeyCode::KeyI);
        // A free key: nothing else changes.
        rebind(&mut keys, KeyAction::Map, KeyCode::KeyN);
        assert_eq!(keys.map, KeyCode::KeyN);
        assert_eq!(keys.inventory, KeyCode::KeyQ);
        // Interact onto the map's key: they swap.
        rebind(&mut keys, KeyAction::Interact, KeyCode::KeyN);
        assert_eq!(keys.interact, KeyCode::KeyN);
        assert_eq!(keys.map, KeyCode::Space);
    }

    #[test]
    fn volume_steps_stay_in_range() {
        assert_eq!(stepped_volume(0.8, 1), 0.9);
        assert_eq!(stepped_volume(1.0, 1), 1.0);
        assert_eq!(stepped_volume(0.05, -1), 0.0);
        assert_eq!(stepped_volume(f32::NAN, 1), 0.1);
    }
}
