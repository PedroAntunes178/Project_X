//! World generation's public face: the requests to change floor, the `Stairs` marker and
//! `generate_floor` (for tests that need a real floor).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

pub use super::generate_floor;

/// The stairs down to the next floor. The `chests` module handles clicks on them: it checks the
/// Tower Key on floor 0 and sends `DescendRequested`.
#[derive(Component, Debug, Default, Reflect)]
pub struct Stairs;

/// A player used the stairs: go one floor down.
#[derive(Message, Debug, Clone, Copy)]
pub struct DescendRequested;

/// Go to a specific floor (Returning Feather -> last city, resuming a save...).
#[derive(Message, Debug, Clone, Copy)]
pub struct TravelRequested {
    pub depth: u32,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<DescendRequested>();
    app.add_message::<TravelRequested>();
}
