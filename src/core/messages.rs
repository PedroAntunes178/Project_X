//! Messages are how modules talk to each other without depending on each other.
//!
//! Write with `MessageWriter<T>`, read with `MessageReader<T>`.
//!
//! Naming convention:
//! - `...Intent` / `...Requested`: someone *wants* something to happen (input, AI). Gameplay
//!   systems read these and decide. Keyboard input and (later) network input both produce intents,
//!   which is what makes co-op possible.
//! - Past tense (`DamageDealt`, `ItemGained`): something *already happened*. Use these for
//!   reactions like XP, UI toasts and sounds.

use bevy::prelude::*;

use super::{items::ItemId, skills::SkillKind};

/// Move `entity` in `direction` (on the XZ plane, length 0..=1). `Vec2::ZERO` means stop.
#[derive(Message, Debug, Clone, Copy)]
pub struct MoveIntent {
    pub entity: Entity,
    pub direction: Vec2,
}

/// `attacker` wants to use its weapon, aiming at `target` (a world position).
#[derive(Message, Debug, Clone, Copy)]
pub struct AttackIntent {
    pub attacker: Entity,
    pub target: Vec3,
}

/// `actor` wants to interact with the nearest `Interactable` in range.
#[derive(Message, Debug, Clone, Copy)]
pub struct InteractIntent {
    pub actor: Entity,
}

/// `target` lost `amount` health (already applied to its `Health`).
#[derive(Message, Debug, Clone, Copy)]
pub struct DamageDealt {
    pub source: Option<Entity>,
    pub target: Entity,
    pub amount: f32,
}

/// `entity` reached 0 health. Sent before it is despawned.
#[derive(Message, Debug, Clone, Copy)]
pub struct EntityDied {
    pub entity: Entity,
    pub killer: Option<Entity>,
    pub position: Vec3,
}

/// `entity` received items (harvesting, loot, crafting output).
#[derive(Message, Debug, Clone, Copy)]
pub struct ItemGained {
    pub entity: Entity,
    pub item: ItemId,
    pub amount: u32,
}

/// `entity` earned XP in `skill`. Senders should already apply `difficulty::xp_scale` if relevant.
#[derive(Message, Debug, Clone, Copy)]
pub struct SkillXpGained {
    pub entity: Entity,
    pub skill: SkillKind,
    pub amount: f32,
}

/// `entity` reached `new_level` in `skill`.
#[derive(Message, Debug, Clone, Copy)]
pub struct SkillLeveledUp {
    pub entity: Entity,
    pub skill: SkillKind,
    pub new_level: u32,
}

/// Every hostile on floor `depth` is dead (optional bonus objective).
#[derive(Message, Debug, Clone, Copy)]
pub struct FloorCleared {
    pub depth: u32,
}

/// A player used the stairs: go to the next floor.
#[derive(Message, Debug, Clone, Copy)]
pub struct DescendRequested;

/// Floor `depth` finished generating and its entities are spawned.
/// Modules that populate the floor (harvesting, enemies) react to this.
#[derive(Message, Debug, Clone, Copy)]
pub struct FloorGenerated {
    pub depth: u32,
}
