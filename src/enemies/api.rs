//! The enemies module's public face: which monster an entity is, boss phases (for the boss bar,
//! music and roars) and its system set.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::MonsterId;

/// Every monster has this: which `MonsterDef` it was spawned from. Other modules use it to look
/// up the definition (its sounds, its name...).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monster(pub MonsterId);

/// The enemy AI systems (in `FixedUpdate`). They run before movement and combat, so intents
/// written this tick are acted on this tick.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EnemySystems;

/// A boss's current phase (1-based) out of `total`, kept up to date by the `enemies` module.
/// The UI can show it next to a boss bar; `BossPhaseChanged` is sent when it changes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct BossPhase {
    pub current: u8,
    pub total: u8,
}

/// A boss entered a new phase (a roar, new moves, faster). Sent by `enemies`; the UI (boss bar)
/// and audio (music change) react to it. Not sent for the starting phase.
#[derive(Message, Debug, Clone, Copy)]
pub struct BossPhaseChanged {
    pub boss: Entity,
    pub phase: u8,
    pub total: u8,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<BossPhaseChanged>();
}
