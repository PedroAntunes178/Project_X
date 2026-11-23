//! The player module's public face: its system sets.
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
