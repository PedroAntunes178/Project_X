//! The foraging module's public face: its system set.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// The foraging gameplay systems (`FixedUpdate`). Order against it if you need to see a
/// gathering in the same tick.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ForagingSystems;
