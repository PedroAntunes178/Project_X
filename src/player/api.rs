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

/// What a player has selected (with the mouse button that doesn't move, right by default): a
/// monster, chest, NPC, station, loot or plant. On the *player* entity, so each player in co-op
/// has their own. The player module adds and removes it (from [`SelectIntent`]) and drops it when
/// the target dies, despawns or the floor changes; the UI draws a marker under `target`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct Selection {
    pub target: Entity,
}

/// Select `target` for `player`, or clear the selection (`None`). Written by input: the mouse
/// select button and Esc, and on a controller the next-target button, right-stick flicks and B.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectIntent {
    pub player: Entity,
    pub target: Option<Entity>,
}

/// The interact key (Space by default) for `player`:
/// - with a selected monster: walk up and attack it;
/// - with something else selected (chest, NPC, station, stairs...): walk there and interact;
/// - with nothing selected: interact with the nearest thing in reach (loot or a plant at your
///   feet, a chest next to you, an NPC); nothing near → nothing happens. It never walks across
///   the map without a selection.
///
/// `attack_nearest` (the controller's A button): with nothing selected and nothing in reach,
/// select the nearest monster close by or in front and attack it.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickInteractIntent {
    pub player: Entity,
    pub attack_nearest: bool,
}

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
    app.add_message::<InteractionOutOfReach>()
        .add_message::<SelectIntent>()
        .add_message::<QuickInteractIntent>();
}
