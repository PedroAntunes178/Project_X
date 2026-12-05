//! Messages are how modules talk to each other without depending on each other.
//!
//! Write with `MessageWriter<T>`, read with `MessageReader<T>`.
//!
//! Naming convention:
//! - `...Intent` / `...Requested`: someone *wants* something to happen (mouse/keyboard input,
//!   AI). Gameplay systems read these and decide. Local input and (later) network input both
//!   produce intents, which is what makes co-op possible.
//! - Past tense (`DamageDealt`, `ItemGained`): something *already happened*. Use these for
//!   reactions like XP, UI toasts and sounds.

use bevy::prelude::*;

use super::ids::{ItemId, SkillId, StatusId};
use super::items::ItemInstance;
use super::stats::Stat;

/// Walk `entity` to `destination` (world position). Movement finds the nearest floor point and
/// follows `FloorGrid::find_path`.
/// Players send it on click; AI sends it too.
#[derive(Message, Debug, Clone, Copy)]
pub struct MoveToIntent {
    pub entity: Entity,
    pub destination: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttackTarget {
    /// Clicked enemy: walk into range and keep attacking it.
    Entity(Entity),
    /// Attack towards a point (e.g. AI swinging at where the player is).
    Point(Vec3),
}

/// Basic weapon attack.
#[derive(Message, Debug, Clone, Copy)]
pub struct AttackIntent {
    pub attacker: Entity,
    pub target: AttackTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilitySlot {
    /// Weapon active rune 0 (Q) or 1 (W).
    Weapon(u8),
    /// Armor active rune 0 (E) or 1 (D).
    Armor(u8),
}

/// An attack *begins* (fact, sent by combat for players and monsters alike). The hit lands
/// `windup_secs` later. The `animation` module uses it for the windup and swing.
#[derive(Message, Debug, Clone, Copy)]
pub struct AttackStarted {
    pub attacker: Entity,
    /// Where the attack is aimed (world position).
    pub aim: Vec3,
    pub windup_secs: f32,
}

/// `entity` was moved discontinuously (spawned, changed floor, Returning Feather...).
/// Smoothed visuals (animation springs, the camera) snap instead of swinging across the map.
/// Whoever teleports an entity sends this.
#[derive(Message, Debug, Clone, Copy)]
pub struct Teleported {
    pub entity: Entity,
}

/// Cast the spell inscribed in `slot`, aimed at `target`.
#[derive(Message, Debug, Clone, Copy)]
pub struct UseAbilityIntent {
    pub caster: Entity,
    pub slot: AbilitySlot,
    pub target: Vec3,
}

/// Deal `amount` damage to `target` through combat's damage pipeline.
///
/// `amount` is the damage *before* the target's defences (armor, Toughness, passives), but
/// after everything on the attacker's side (stats, statuses, crits). Combat then lowers
/// `Health`, writes `DamageDealt` and, at 0 health, `EntityDied`.
///
/// The sender is responsible for checking factions first (see `combat::rules::can_hurt`).
/// Damage over time (`DamageKind::Status`) ignores the target's defences.
#[derive(Message, Debug, Clone, Copy)]
pub struct DamageRequested {
    pub source: Option<Entity>,
    pub target: Entity,
    pub amount: f32,
    pub kind: DamageKind,
    /// Stat the *source* trains by landing this hit, if it's a player (Strength for melee,
    /// Dexterity for projectiles). Abilities train Magic when cast instead, so they use `None`.
    pub trains: Option<Stat>,
}

/// Interact with `target` (clicked) or, if `None`, the nearest `Interactable` in range.
#[derive(Message, Debug, Clone, Copy)]
pub struct InteractIntent {
    pub actor: Entity,
    pub target: Option<Entity>,
}

/// Pause or resume. Any player can pause; in co-op it pauses everyone.
#[derive(Message, Debug, Clone, Copy)]
pub struct PauseRequested {
    pub paused: bool,
}

/// Add a status effect to `target` (from potions, spells, monster attacks, food...).
#[derive(Message, Debug, Clone, Copy)]
pub struct ApplyStatus {
    pub target: Entity,
    pub status: StatusId,
    pub seconds: f32,
    pub potency: f32,
    /// `Some(n)` for hit-based statuses (weapon coatings): the status ends after `n` hits.
    pub charges: Option<u32>,
    pub source: Option<Entity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageKind {
    /// A basic weapon attack. Triggers on-hit statuses (weapon coatings).
    Attack,
    /// An inscribed ability.
    Ability,
    /// A thrown item.
    Thrown,
    /// Damage over time from a status (burning, poison).
    Status,
}

/// `target` lost `amount` health (already applied to its `Health`).
#[derive(Message, Debug, Clone, Copy)]
pub struct DamageDealt {
    pub source: Option<Entity>,
    pub target: Entity,
    pub amount: f32,
    pub kind: DamageKind,
}

/// `entity` reached 0 health. Sent before it is despawned.
#[derive(Message, Debug, Clone, Copy)]
pub struct EntityDied {
    pub entity: Entity,
    pub killer: Option<Entity>,
    pub position: Vec3,
}

/// `entity` should receive items (gathering, loot, crafting output, merchant).
/// The `inventory` module adds them. `instance` is set for unique items (keys, gear).
#[derive(Message, Debug, Clone)]
pub struct ItemGained {
    pub entity: Entity,
    pub item: ItemId,
    pub amount: u32,
    pub instance: Option<ItemInstance>,
}

impl ItemGained {
    pub fn stack(entity: Entity, item: ItemId, amount: u32) -> Self {
        Self {
            entity,
            item,
            amount,
            instance: None,
        }
    }
}

/// An item was used up (drunk, eaten, thrown, tool used). The `inventory` module removes it.
#[derive(Message, Debug, Clone, Copy)]
pub struct ItemConsumed {
    pub entity: Entity,
    pub item: ItemId,
}

#[derive(Message, Debug, Clone, Copy)]
pub struct GoldGained {
    pub entity: Entity,
    pub amount: u32,
}

/// `entity` earned XP in `skill`. Senders should already apply `difficulty::xp_scale` if relevant.
#[derive(Message, Debug, Clone, Copy)]
pub struct SkillXpGained {
    pub entity: Entity,
    pub skill: SkillId,
    pub amount: f32,
    /// What the XP came from (the enemy hit, the plant gathered, the station used...).
    /// With `Some`, progression gives less XP for the same source over and over (diminishing
    /// returns). `None` for gains that are already scaled or shouldn't diminish (orbs, quests).
    pub source: Option<Entity>,
}

/// `entity` trained `stat` (e.g. Toughness from taking damage). Progression applies it.
#[derive(Message, Debug, Clone, Copy)]
pub struct StatXpGained {
    pub entity: Entity,
    pub stat: Stat,
    pub amount: f32,
    /// What the XP came from (the enemy hit, the plant gathered, the station used...).
    /// With `Some`, progression gives less XP for the same source over and over (diminishing
    /// returns). `None` for gains that are already scaled or shouldn't diminish (orbs, quests).
    pub source: Option<Entity>,
}

/// Floor `depth` finished building and its `FloorGrid` resource is in place.
/// Modules that populate the floor (foraging, enemies, chests, NPCs) react to this.
#[derive(Message, Debug, Clone, Copy)]
pub struct FloorGenerated {
    pub depth: u32,
}

/// The run is over: the player died or beat the final boss. Leaderboard and past-life
/// saving react to this; then the game goes to `AppState::RunOver`.
#[derive(Message, Debug, Clone)]
pub struct RunEnded {
    pub victory: bool,
    pub depth: u32,
    pub elapsed_secs: f32,
    /// e.g. "Slain by Stone Warden". `None` on victory.
    pub cause: Option<String>,
}

// ---------------------------------------------------------------- item use (effects module)

/// Recover part of the past life's XP (Past Knowledge Orb). Handled in Phase 2
/// (see `docs/design/progression.md`).
#[derive(Message, Debug, Clone, Copy)]
pub struct RecallPastLifeRequested {
    pub entity: Entity,
}
