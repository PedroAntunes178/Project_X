//! Co-op: whose window is this?
//!
//! A window (inventory, shop, dialogue, crafting, map...) stops the game for everyone, and opens
//! in the middle of the screen as in single-player. So everyone can tell whose it is, a banner
//! at the top names its owner ("P2 · Orc Raider · Shop") in that player's colour.
//!
//! Every window takes its owner (`WindowOwner`) from what opened it: the module that opens a
//! shop, a dialogue, a station or the map for a player puts it on the window's root. Only the
//! owner's device then drives and closes the window:
//! - controllers: `widgets::keyboard_navigation` and `gamepad.rs` listen only to the owner's;
//! - the keyboard and mouse: [`keep_others_off_windows`] drops their input while the open window
//!   belongs to a controller player.
//!
//! [`claim_window_owners`] is only a fallback for a window opened without an owner (the bug
//! report): it goes to the player on the device used last.

use bevy::input::mouse::MouseWheel;
use bevy::picking::input::PointerInputSettings;
use bevy::prelude::*;

use crate::core::components::{ModalWindow, Player};
use crate::core::input::{InputDevice, LastInput};
use crate::core::monsters::CharacterDef;
use crate::core::party::{ControlledBy, PlayerDevice, PlayerSlot, PlaysCharacter, WindowOwner};
use crate::core::registry::Registry;
use crate::core::states::{AppState, GameMode, PauseMenuOpen};

use super::theme;

/// Above every window.
const BANNER_Z: GlobalZIndex = GlobalZIndex(2_500);

/// The banner naming the owner of the open window.
#[derive(Component, Debug)]
pub struct WindowOwnerBanner;

/// The banner's text.
#[derive(Component, Debug)]
pub struct WindowOwnerText;

/// Gives a co-op window opened without a `WindowOwner` one: the player on the device used last.
pub fn claim_window_owners(
    mut commands: Commands,
    mode: Res<GameMode>,
    last_input: Option<Res<LastInput>>,
    new_windows: Query<Entity, (Added<ModalWindow>, Without<WindowOwner>)>,
    players: Query<(Entity, Option<&ControlledBy>), With<Player>>,
) {
    if *mode != GameMode::Coop {
        return;
    }
    for window in &new_windows {
        let last_input = last_input.as_deref().copied().unwrap_or_default();
        let owner = players
            .iter()
            .filter(|(_, device)| {
                let device = device.map(|d| d.0);
                match (last_input.device, last_input.gamepad) {
                    (InputDevice::Gamepad, Some(pad)) => device.is_none_or(|d| d.uses_pad(pad)),
                    _ => device.is_none_or(|d| d.uses_keyboard()),
                }
            })
            .map(|(player, _)| player)
            .min();
        if let Some(owner) = owner {
            commands.entity(window).insert(WindowOwner(owner));
        }
    }
}

/// May the keyboard and mouse drive the open windows? Yes when no window is open, or when one
/// of them belongs to everyone (no owner) or to a player on the keyboard and mouse.
/// `windows`: the open windows' owners; `device_of`: a player's device.
pub fn keyboard_may_drive<'a>(
    mut windows: impl Iterator<Item = Option<&'a WindowOwner>>,
    device_of: impl Fn(Entity) -> Option<PlayerDevice>,
) -> bool {
    let mut any = false;
    let mine = windows.any(|owner| {
        any = true;
        // A player without a device (tests, single-player) plays on everything.
        owner.is_none_or(|owner| device_of(owner.0).is_none_or(|d| d.uses_keyboard()))
    });
    mine || !any
}

/// Co-op: while the open window belongs to a controller player, the keyboard and mouse do nothing.
///
/// The controllers of other players are already ignored where windows read them. The keyboard
/// and mouse need this extra step: several systems read keys (Esc closes the top window, the map
/// key closes the map) and Bevy's UI reads the mouse by itself (clicks, hovering). So right after
/// Bevy has read the input (`PreUpdate`), and before a controller's B or Start become key taps
/// (`gamepad.rs`), this drops the keyboard's and mouse buttons' presses and the mouse wheel, and
/// turns off the mouse pointer (`PointerInputSettings`) until the window closes.
///
/// The pause menu, once open, takes everyone's input, like in `gamepad.rs`.
#[allow(clippy::too_many_arguments)]
pub fn keep_others_off_windows(
    mode: Option<Res<GameMode>>,
    menu: Option<Res<PauseMenuOpen>>,
    windows: Query<Option<&WindowOwner>, With<ModalWindow>>,
    devices: Query<&ControlledBy>,
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mouse: Option<ResMut<ButtonInput<MouseButton>>>,
    wheel: Option<ResMut<Messages<MouseWheel>>>,
    pointer: Option<ResMut<PointerInputSettings>>,
    mut blocked: Local<bool>,
) {
    let coop = mode.is_some_and(|m| *m == GameMode::Coop);
    let menu_open = menu.is_some_and(|m| m.0);
    let block = coop
        && !menu_open
        && !keyboard_may_drive(windows.iter(), |player| {
            devices.get(player).ok().map(|d| d.0)
        });
    // The mouse pointer: off while blocked, back on afterwards (only if we turned it off).
    if block != *blocked
        && let Some(mut pointer) = pointer
    {
        pointer.is_mouse_enabled = !block;
    }
    *blocked = block;
    if !block {
        return;
    }
    if let Some(mut keys) = keys {
        keys.reset_all();
    }
    if let Some(mut mouse) = mouse {
        mouse.reset_all();
    }
    if let Some(mut wheel) = wheel {
        wheel.clear();
    }
}

/// "Inventory window" → "Inventory": what kind of window a root `Name` says it is.
pub fn window_kind(name: &str) -> &str {
    name.strip_suffix(" window").unwrap_or(name)
}

/// Shows the banner while a co-op window is open, naming its owner.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show_window_owner(
    mut commands: Commands,
    mode: Res<GameMode>,
    characters: Res<Registry<CharacterDef>>,
    windows: Query<(&WindowOwner, Option<&Name>), With<ModalWindow>>,
    players: Query<(&PlayerSlot, Option<&PlaysCharacter>)>,
    banners: Query<Entity, With<WindowOwnerBanner>>,
    mut texts: Query<(&mut Text, &mut TextColor), With<WindowOwnerText>>,
) {
    // The newest window is on top; any open one will do, there is one at a time.
    let owner = windows
        .iter()
        .filter_map(|(owner, name)| Some((players.get(owner.0).ok()?, name)))
        .last();
    let Some(((slot, character), name)) = owner.filter(|_| *mode == GameMode::Coop) else {
        for banner in &banners {
            commands.entity(banner).despawn();
        }
        return;
    };
    let character = character
        .and_then(|c| characters.get(c.0))
        .map_or("", |c| c.name);
    let mut label = format!("P{} · {character}", slot.0 + 1);
    if let Some(name) = name {
        label = format!("{label} · {}", window_kind(name.as_str()));
    }
    if let Ok((mut text, mut color)) = texts.single_mut() {
        if text.0 != label {
            text.0 = label;
        }
        color.set_if_neq(TextColor(slot.color()));
        return;
    }
    if !banners.is_empty() {
        return; // spawned this frame; its text arrives next frame
    }
    commands.spawn((
        Name::new("Window owner banner"),
        WindowOwnerBanner,
        BANNER_Z,
        DespawnOnExit(AppState::InRun),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                padding: UiRect::axes(px(14), px(6)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.85)),
            Pickable::IGNORE,
            children![(
                WindowOwnerText,
                theme::text(label, 20.0, slot.color()),
                Pickable::IGNORE,
            )],
        )],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_keyboard_players_windows_take_the_keyboard() {
        let keyboard_player = Entity::from_raw_u32(1).unwrap();
        let pad_player = Entity::from_raw_u32(2).unwrap();
        let pad = Entity::from_raw_u32(9).unwrap();
        let device_of = |player: Entity| {
            Some(if player == keyboard_player {
                PlayerDevice::KeyboardMouse
            } else {
                PlayerDevice::Gamepad(pad)
            })
        };
        let mine = WindowOwner(keyboard_player);
        let theirs = WindowOwner(pad_player);
        assert!(keyboard_may_drive(std::iter::empty(), device_of));
        assert!(keyboard_may_drive([Some(&mine)].into_iter(), device_of));
        assert!(!keyboard_may_drive([Some(&theirs)].into_iter(), device_of));
        // A window that belongs to everyone (no owner).
        assert!(keyboard_may_drive([None].into_iter(), device_of));
    }

    #[test]
    fn window_names_become_kinds() {
        assert_eq!(window_kind("Inventory window"), "Inventory");
        assert_eq!(window_kind("Full map"), "Full map");
    }
}
