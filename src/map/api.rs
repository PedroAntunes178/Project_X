//! The map module's public face: `RevealFloorRequested` (the Cartographer's Scroll) and
//! `ToggleMapRequested` (a controller's map button).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// Reveal the whole current floor on the map, secret entrances included (Cartographer's Scroll).
/// The `map` module handles it.
#[derive(Message, Debug, Clone, Copy)]
pub struct RevealFloorRequested {
    /// Who read the scroll.
    pub requester: Entity,
}

/// Open the full map for `player`, or close it if it is theirs. Sent by the UI for a controller's
/// map button (Select); the map key does the same for the keyboard player. The full map belongs
/// to the player who opened it: in co-op only their device closes it.
#[derive(Message, Debug, Clone, Copy)]
pub struct ToggleMapRequested {
    pub player: Entity,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<RevealFloorRequested>();
    app.add_message::<ToggleMapRequested>();
}
