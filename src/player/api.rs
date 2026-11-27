//! The player module's public face: its system sets, the reach rule for interacting with
//! things, and the message sent when something can't be reached.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// The movement systems (in `FixedUpdate`). Other modules can order against them, e.g. combat
/// checking attack range `.after(MovementSystems)` to see this tick's positions.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MovementSystems;

/// The input systems (in `Update`) that turn mouse and keyboard into intents. Systems that fake
/// input (demos, tests) or must see this frame's intents can order against it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlayerInputSystems;

pub use super::reach::{REACH_SLACK, can_get_to, within_reach};

/// What the mouse cursor points at (a `SystemParam`), the same ray cast a click uses. The UI
/// uses it to name the thing under the mouse.
pub use super::input::{ClickTarget, CursorPick};

/// The player clicked something interactable, but couldn't get to it: the walk ended and it is
/// still out of reach (behind a wall, on a ledge, across water). Sent by the player module; the
/// UI shows a toast.
#[derive(Message, Debug, Clone, Copy)]
pub struct InteractionOutOfReach {
    pub actor: Entity,
    pub target: Entity,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<InteractionOutOfReach>();
}
