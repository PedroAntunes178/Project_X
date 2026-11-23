//! The chests module's public face. `Opened` is defined ahead of task 16 because the
//! animation module already reacts to it.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// Put on a chest (or anything with a lid) when it opens. A part named `Lid` swings open
/// (around its pivot, which should be the hinge); a model without one hops instead.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Opened;
