//! The audio module's public face: `PlaySound`, for one-off sounds that no other message
//! already describes.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::SoundId;

/// Play a one-off sound (when no other message already describes what happened).
/// `at` = world position for spatial sounds; `None` = play it flat (UI, notifications).
#[derive(Message, Debug, Clone, Copy)]
pub struct PlaySound {
    pub sound: SoundId,
    pub at: Option<Vec3>,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<PlaySound>();
}
