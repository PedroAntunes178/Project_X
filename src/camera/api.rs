//! The camera module's public face: the game camera markers.

use bevy::prelude::*;

pub use super::PlayerCamera;

/// On the game camera the mouse cursor is over right now (the keyboard player's clicks and the
/// hover label ray-cast through it). With a split screen that is the camera whose picture is
/// under the cursor; otherwise the one camera that renders.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct CursorCamera;

/// Which player a game camera follows (`None` before any player exists).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewOf(pub Option<Entity>);
