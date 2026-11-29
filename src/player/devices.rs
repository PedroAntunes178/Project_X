//! Which device drives which player during a run (local co-op, task 33).
//!
//! The devices are chosen at character select (`core::party::Party`) and given to the player
//! entities when they spawn (`ControlledBy`). During the run this file handles what can change:
//! - [`release_unplugged_pads`]: a player whose controller is unplugged becomes
//!   `PlayerDevice::Unclaimed`, and a co-op run pauses (nobody can steer that character);
//! - [`claim_devices`]: the next free device that presses a button takes an unclaimed player
//!   (plugging the controller back in and pressing a button is enough; it also hands out the
//!   devices of a continued co-op run);
//! - [`leave_party`]: a player leaves (only in the hub). With one player left the game is
//!   single-player again and every device drives that player.

use bevy::input::gamepad::GamepadConnectionEvent;
use bevy::prelude::*;

use crate::core::components::Player;
use crate::core::messages::PauseRequested;
use crate::core::party::{
    ControlledBy, Party, PartyMember, PlayerDevice, PlayerSlot, PlaysCharacter,
};
use crate::core::states::RunState;

use super::api::LeaveRequested;

/// A controller was unplugged: its player waits for a device (and a co-op run pauses).
pub(super) fn release_unplugged_pads(
    mut connections: MessageReader<GamepadConnectionEvent>,
    mut players: Query<(&mut ControlledBy, Option<&PlayerSlot>), With<Player>>,
    mut pause: MessageWriter<PauseRequested>,
) {
    for event in connections.read() {
        if !event.disconnected() {
            continue;
        }
        for (mut device, slot) in &mut players {
            if device.0 == PlayerDevice::Gamepad(event.gamepad) {
                info!(
                    "{}'s controller was unplugged: press a button on a free device to take over",
                    slot.map_or("a player".to_string(), |s| s.label())
                );
                device.0 = PlayerDevice::Unclaimed;
                pause.write(PauseRequested { paused: true });
            }
        }
    }
}

/// Gives an unclaimed player (lowest slot first) to the first free device that presses a
/// button: the keyboard or mouse, or a controller nobody uses.
pub(super) fn claim_devices(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut players: Query<(Entity, &mut ControlledBy, Option<&PlayerSlot>), With<Player>>,
) {
    let mut waiting: Vec<(Option<PlayerSlot>, Entity)> = players
        .iter()
        .filter(|(_, device, _)| device.0 == PlayerDevice::Unclaimed)
        .map(|(entity, _, slot)| (slot.copied(), entity))
        .collect();
    if waiting.is_empty() {
        return;
    }
    waiting.sort();
    let taken: Vec<PlayerDevice> = players.iter().map(|(_, device, _)| device.0).collect();
    let free = |device: PlayerDevice| !taken.iter().any(|t| claims(*t, device));

    let mut pressed = Vec::new();
    let keyboard = keys.is_some_and(|k| k.get_just_pressed().next().is_some())
        || mouse.is_some_and(|m| m.get_just_pressed().next().is_some());
    if keyboard && free(PlayerDevice::KeyboardMouse) {
        pressed.push(PlayerDevice::KeyboardMouse);
    }
    for (pad, gamepad) in &gamepads {
        if gamepad.get_just_pressed().next().is_some() && free(PlayerDevice::Gamepad(pad)) {
            pressed.push(PlayerDevice::Gamepad(pad));
        }
    }
    for ((slot, player), device) in waiting.into_iter().zip(pressed) {
        if let Ok((_, mut controlled, _)) = players.get_mut(player) {
            info!(
                "{} now plays on {}",
                slot.map_or("a player".to_string(), |s| s.label()),
                device.label()
            );
            controlled.0 = device;
        }
    }
}

/// Does a player on `owner` already use `device`?
fn claims(owner: PlayerDevice, device: PlayerDevice) -> bool {
    match owner {
        PlayerDevice::Any => true,
        PlayerDevice::Unclaimed => false,
        own => own == device,
    }
}

/// A player leaves the run (only in the hub, and never the last one). Their character is
/// removed, the `Party` shrinks (so `GameMode` follows), and a lone player left behind gets
/// every device again.
#[allow(clippy::type_complexity)]
pub(super) fn leave_party(
    mut commands: Commands,
    mut requests: MessageReader<LeaveRequested>,
    run: Option<Res<RunState>>,
    party: Option<ResMut<Party>>,
    mut players: Query<
        (
            Entity,
            &mut ControlledBy,
            Option<&PlayerSlot>,
            Option<&PlaysCharacter>,
        ),
        With<Player>,
    >,
) {
    let mut left = Vec::new();
    for request in requests.read() {
        let in_hub = run.as_ref().is_some_and(|run| run.depth == 0);
        let staying = players.iter().filter(|(e, ..)| !left.contains(e)).count();
        if !in_hub || staying <= 1 || !players.contains(request.player) {
            info!("leaving is only possible in the hub, and not for the last player");
            continue;
        }
        info!("{} left the game", request.player);
        commands.entity(request.player).despawn();
        left.push(request.player);
    }
    if left.is_empty() {
        return;
    }
    // The party is rebuilt from who is still here, in slot order.
    let mut staying: Vec<_> = players
        .iter_mut()
        .filter(|(entity, ..)| !left.contains(entity))
        .collect();
    staying.sort_by_key(|(entity, _, slot, _)| (slot.copied(), *entity));
    if staying.len() == 1 {
        staying[0].1.0 = PlayerDevice::Any;
    }
    let Some(mut party) = party else {
        return;
    };
    let fallback = run.as_ref().map(|run| run.character);
    party.members = staying
        .iter()
        .filter_map(|(_, device, _, character)| {
            let character = character.map(|c| c.0).or(fallback)?;
            Some(PartyMember {
                character,
                device: device.0,
            })
        })
        .collect();
}
