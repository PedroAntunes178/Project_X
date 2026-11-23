//! The runes module's public face: `AbilityLearned`. Defined ahead of task 10 because
//! scrolls, NPCs and chests teach abilities.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::AbilityId;

/// `entity` learned an ability this run (read a rune, rune teacher, NPC...).
/// The `runes` module adds it to `RunState::known_abilities`.
#[derive(Message, Debug, Clone, Copy)]
pub struct AbilityLearned {
    pub entity: Entity,
    pub ability: AbilityId,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<AbilityLearned>();
}
