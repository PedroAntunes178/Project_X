//! The controller's menu buttons: B (back), Start (pause) and Select (map, held: inventory).
//!
//! The rest of the game already reacts to keys for B and Start: Esc closes the top window or
//! pauses (`pause.rs`), goes back in the main menu (`menu.rs`), and closes the map and the bug
//! report (their own modules). Rather than teach every one of those systems about controllers,
//! [`gamepad_menu_keys`] turns these controller buttons into a tap of the matching key, right
//! after Bevy has read the input (`PreUpdate`). Every system that reads keys then sees an
//! ordinary key press, with the player's own bindings.
//!
//! Select is different: the map and the inventory are one player's windows, so a key tap would
//! lose whose controller it was. Select asks for that controller's player's map
//! (`ToggleMapRequested`) or inventory ([`ToggleInventory`]) instead.
//!
//! Gameplay buttons (spells, interact, quick slots) don't go through here: the `player` module
//! turns them into intents, like every other input.
//!
//! This file also pauses a single-player run when its controller is unplugged.

use bevy::input::gamepad::GamepadConnectionEvent;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::core::components::{ModalWindow, Player};
use crate::core::input::{InputDevice, LastInput, text_field_has_focus};
use crate::core::messages::PauseRequested;
use crate::core::party::{ControlledBy, WindowOwner, has_window_open};
use crate::core::settings::{PAD_BACK, PAD_PAUSE, Settings};
use crate::core::states::{AppState, GameMode, PauseState};
use crate::map::api::ToggleMapRequested;

use super::inventory::ToggleInventory;
use super::lobby::Lobby;

/// Hold the map button this long (seconds) and it opens the inventory instead of the map.
pub const LONG_PRESS_SECS: f64 = 0.5;

/// When each controller's map button went down, and whether the long press already fired.
#[derive(Resource, Debug, Default)]
pub struct MapButtonHeld(Vec<(Entity, f64, bool)>);

/// Presses and releases `key` in the same frame: `just_pressed(key)` is true this frame, and
/// nothing stays held.
fn tap(keys: &mut ButtonInput<KeyCode>, key: KeyCode) {
    keys.press(key);
    keys.release(key);
}

/// Controller B, Start and Select → taps of the pause (Esc), map and inventory keys.
///
/// - **Start** pauses during play (`PauseRequested`); elsewhere it taps the pause key: resume,
///   or close the top window.
/// - **B** taps it only where "back" makes sense: in menus, the pause menu or an open window.
///   During play B clears the selection instead (the `player` module), and never pauses.
/// - **Select** opens or closes that controller's player's map when released quickly, and their
///   inventory once held for [`LONG_PRESS_SECS`] (only in a run, and not while typing).
///
/// Co-op: each controller belongs to one player. Its B and Start act on a window only when
/// its own player has one open (`WindowOwner`); while someone else's window is open (the game is
/// frozen for everyone) they do nothing; otherwise that player is playing, and Start pauses.
/// A controller nobody plays on does nothing during a run.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn gamepad_menu_keys(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    app_state: Option<Res<State<AppState>>>,
    pause_state: Option<Res<State<PauseState>>>,
    open_windows: Query<Option<&WindowOwner>, With<ModalWindow>>,
    gamepads: Query<(Entity, &Gamepad)>,
    players: Query<(Entity, Option<&ControlledBy>), With<Player>>,
    mut held: ResMut<MapButtonHeld>,
    lobby: Option<Res<Lobby>>,
    mut pause: MessageWriter<PauseRequested>,
    mut inventory: MessageWriter<ToggleInventory>,
    mut map: MessageWriter<ToggleMapRequested>,
) {
    let Some(mut keys) = keys else {
        return;
    };
    let in_run = app_state
        .as_ref()
        .is_some_and(|s| *s.get() == AppState::InRun);
    // Character select: Start joins (see `lobby.rs`), and in co-op every controller has its
    // own B there; only a lone player's B means "back".
    let selecting = app_state.is_some_and(|s| *s.get() == AppState::CharacterSelect);
    let lobby_coop = lobby.as_ref().is_some_and(|lobby| lobby.is_coop());
    let running = in_run
        && pause_state
            .as_ref()
            .is_none_or(|s| *s.get() == PauseState::Running);
    // The player a controller drives (`None` outside a run, or a controller nobody plays on).
    let player_of = |pad: Entity| {
        players
            .iter()
            .filter(|(_, device)| device.is_none_or(|d| d.0.uses_pad(pad)))
            .map(|(entity, _)| entity)
            .min()
    };
    let pause_key = settings.keys.pause;

    for (pad, gamepad) in &gamepads {
        let player = player_of(pad);
        if in_run && player.is_none() {
            continue; // nobody plays on this controller (it can claim a player, see `player`)
        }
        let playing =
            running && player.is_none_or(|player| !has_window_open(player, open_windows.iter()));
        // A window stops the game for everyone, but only its owner closes it: another player's
        // B and Start do nothing meanwhile (the pause menu, once open, takes everyone's).
        let menu_open = pause_state
            .as_ref()
            .is_some_and(|s| *s.get() == PauseState::Paused);
        let someone_elses_window = in_run
            && !menu_open
            && !open_windows.is_empty()
            && player.is_some_and(|player| !has_window_open(player, open_windows.iter()));
        if someone_elses_window {
            continue;
        }
        // During play Start pauses straight away (Esc would first clear the selection).
        if gamepad.just_pressed(PAD_PAUSE) && playing {
            pause.write(PauseRequested { paused: true });
            continue;
        }
        if selecting {
            if gamepad.just_pressed(PAD_BACK) && !lobby_coop {
                tap(&mut keys, KeyCode::Escape);
            }
            continue;
        }
        let back = gamepad.just_pressed(PAD_BACK) && !playing;
        if gamepad.just_pressed(PAD_PAUSE) || back {
            tap(&mut keys, pause_key);
            // A few screens listen for Esc itself (character select, the bug report box).
            tap(&mut keys, KeyCode::Escape);
        }
    }

    // Select: map on a short press, inventory on a long one. Shortcuts, so not while typing.
    let typing = text_field_has_focus(focus.as_deref(), &windows);
    let now = time.elapsed_secs_f64();
    let map_button = settings.gamepad.buttons.map;
    held.0.retain(|(pad, ..)| gamepads.contains(*pad));
    for (entity, gamepad) in &gamepads {
        if gamepad.just_pressed(map_button) {
            held.0.retain(|(pad, ..)| *pad != entity);
            held.0.push((entity, now, false));
        }
        let Some(index) = held.0.iter().position(|(pad, ..)| *pad == entity) else {
            continue;
        };
        let (_, since, fired) = held.0[index];
        let usable = in_run && !typing;
        if !fired && now - since >= LONG_PRESS_SECS && gamepad.pressed(map_button) {
            if usable && let Some(player) = player_of(entity) {
                inventory.write(ToggleInventory { player });
            }
            held.0[index].2 = true;
        }
        if gamepad.just_released(map_button) || !gamepad.pressed(map_button) {
            if !fired
                && now - since < LONG_PRESS_SECS
                && usable
                && let Some(player) = player_of(entity)
            {
                map.write(ToggleMapRequested { player });
            }
            held.0.remove(index);
        }
    }
}

/// Pauses a single-player run when the controller in use is unplugged (you can't reach for
/// the pause button on a controller that's gone). Runs before [`LastInput`] forgets it.
#[allow(clippy::too_many_arguments)]
pub fn pause_when_controller_lost(
    mut connections: MessageReader<GamepadConnectionEvent>,
    last: Res<LastInput>,
    app_state: Option<Res<State<AppState>>>,
    pause_state: Option<Res<State<PauseState>>>,
    mode: Option<Res<GameMode>>,
    players: Query<(), With<Player>>,
    mut pause: MessageWriter<PauseRequested>,
) {
    let lost_active = connections
        .read()
        .any(|event| event.disconnected() && Some(event.gamepad) == last.gamepad);
    let running = app_state.is_some_and(|s| *s.get() == AppState::InRun)
        && pause_state.is_some_and(|s| *s.get() == PauseState::Running);
    let single = mode.is_none_or(|m| *m == GameMode::SinglePlayer) && players.iter().count() <= 1;
    if lost_active && last.device == InputDevice::Gamepad && running && single {
        info!("the controller was disconnected: pausing");
        pause.write(PauseRequested { paused: true });
    }
}

/// Whether hints should show controller buttons (the controller was used last).
pub fn pad_hints(last: &LastInput) -> bool {
    last.device == InputDevice::Gamepad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_is_seen_this_frame_and_not_held() {
        let mut keys = ButtonInput::<KeyCode>::default();
        tap(&mut keys, KeyCode::KeyM);
        assert!(keys.just_pressed(KeyCode::KeyM));
        assert!(!keys.pressed(KeyCode::KeyM));
    }
}
