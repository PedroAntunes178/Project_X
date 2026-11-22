//! Components shared by several modules.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::grid::{PointId, StationKind, StationQuality};
use super::ids::{ItemId, ModelId, RaceId};
use super::items::WeaponStats;

/// Marks a player-controlled character. Query with `With<Player>` and loop,
/// so co-op (several players) works later without rewrites.
#[derive(Component, Debug, Default, Reflect)]
pub struct Player;

#[derive(Component, Debug, Clone, Copy, Reflect, Serialize, Deserialize)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

impl Health {
    pub fn new(max: f32) -> Self {
        Self { current: max, max }
    }

    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }
}

/// Who is friends with whom. Combat uses this to decide valid targets.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum Faction {
    Player,
    /// Attacks players on sight.
    Hostile,
    /// Never attacks; can be hunted (tutorial-floor creatures, wildlife).
    Passive,
    /// NPCs in the hub and cities. Can't be attacked.
    Neutral,
}

/// Character/creature level. Used for XP scaling (see `difficulty::xp_scale`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub struct Level(pub u32);

/// The floor point an entity stands on (see `core::grid`). Movement keeps it in sync with the
/// entity's `Transform`; use `FloorGrid::nearest_point` to find it from a world position.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub struct FloorPos(pub PointId);

/// Index of the `FloorGrid::spawns` entry this entity came from. Lets `FloorMemory`
/// remember opened chests and gathered plants across visits.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct SpawnIndex(pub u32);

/// A plant (herb, berry, mushroom...) that gives `item` when gathered. One click, no long harvest.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Gatherable {
    pub item: ItemId,
    pub amount: u32,
}

/// Something the player can interact with by clicking it (chest, NPC, station, stairs, plant...).
/// `radius` is how close the player must walk before the interaction happens.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Interactable {
    pub radius: f32,
}

/// The stairs down to the next floor. Interacting sends `DescendRequested`.
/// On floor 0 they need the Tower Key.
#[derive(Component, Debug, Default, Reflect)]
pub struct Stairs;

/// The resolved stats an entity attacks with. For players, the `inventory` module keeps it
/// in sync with the equipped weapon; monsters get it from their `MonsterDef`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Weapon(pub WeaponStats);

/// Flat damage reduction. Set by the `inventory` module from equipped armor, read by combat.
#[derive(Component, Debug, Clone, Copy, Default, Reflect)]
pub struct Armor(pub f32);

/// Base movement speed in meters per second (Agility, statuses and terrain modify it).
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct MoveSpeed(pub f32);

/// What this entity looks like. Gameplay code only adds this; the `art` module attaches the
/// actual mesh (placeholder shape or Blender model) as a child entity.
///
/// `#[require(...)]` makes Bevy add `Transform` and `Visibility` automatically when `Model` is
/// added: the visual child needs both on its parent to be positioned and shown.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[require(Transform, Visibility)]
pub struct Model(pub ModelId);

/// Carrying more than the carry capacity. Set by the `inventory` module; movement multiplies
/// speed by `stats::ENCUMBERED_SPEED_MULTIPLIER` while it's present.
#[derive(Component, Debug, Clone, Copy, Default, Reflect)]
pub struct Encumbered;

/// A crafting station entity (cauldron, campfire, rune desk / rune stone).
/// Station windows can't be opened while a hostile is within `STATION_HOSTILE_RADIUS`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct Station {
    pub kind: StationKind,
    pub quality: StationQuality,
}

/// Station windows are blocked while a hostile is closer than this (world units).
pub const STATION_HOSTILE_RADIUS: f32 = 8.0;

/// Put this on the root entity of every window (inventory, crafting, shop, dialogue, map...).
/// In single-player, the game freezes while any `ModalWindow` exists; in co-op it doesn't.
#[derive(Component, Debug, Clone, Copy, Default, Reflect)]
pub struct ModalWindow;

/// Current movement velocity (world m/s). Written by movement (gameplay, `FixedUpdate`); read
/// by animation (walk cycles, lean, foot stepping). Zero when standing still.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct Velocity(pub Vec3);

/// The race (body type) of a character or NPC, from its `CharacterDef`. Decides how worn
/// armor looks and checks `Requirement::Race`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct Race(pub RaceId);

/// Marks a player who died. Players aren't despawned (the run-over screen and saves still
/// need them); combat ignores entities with `Dead`.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Dead;

/// The entity is using a tool (Returning Feather, Cartographer's Scroll). When `remaining_secs`
/// reaches 0 the tool's effects happen and the item is used up; taking damage or being frozen
/// first cancels it (the item is kept). The UI can draw a progress bar from `progress()`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Channeling {
    pub item: ItemId,
    pub total_secs: f32,
    pub remaining_secs: f32,
}

impl Channeling {
    /// 0.0 when started, 1.0 when done.
    pub fn progress(&self) -> f32 {
        if self.total_secs <= 0.0 {
            return 1.0;
        }
        (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }
}

/// One chunk of terrain (about 8 × 8 quads). Its children hold the meshes and lights.
/// Hide it (`Visibility::Hidden`) to hide that part of the floor, e.g. for fog of war.
#[derive(Component, Debug, Clone)]
pub struct TerrainChunk {
    /// Chunk coordinates: world (x, z) divided by the chunk size, rounded down.
    pub key: IVec2,
    /// The points whose ground or props are drawn in this chunk (sorted).
    pub points: Vec<PointId>,
}

/// Which mesh of a chunk an entity is.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainPart {
    /// Walkable surface: ground, ramps, cliffs and bridges. Click targets.
    Ground,
    Liquid,
    /// Wall props, decorations, waterfalls, doors.
    Props,
}

/// A boss's current phase (1-based) out of `total`, kept up to date by the `enemies` module.
/// The UI can show it next to a boss bar; `BossPhaseChanged` is sent when it changes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct BossPhase {
    pub current: u8,
    pub total: u8,
}
