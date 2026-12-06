//! The art module's public face: what other modules may ask of the visuals.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// Draw an outline around this entity's model (all its meshes, including the ones the
/// animation module adds later, like a weapon in the hand). Remove the component to take the
/// outline away. The UI puts it on whatever a click would pick, before the click.
///
/// The kind only chooses the colour; how the outline looks is up to the art module
/// (`art::outline`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum Outline {
    /// Something you attack (red, like the selection ring on monsters).
    Monster,
    /// Something you use: a chest, NPC, station, door, loot... (gold, like its ring).
    Thing,
}
