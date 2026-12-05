//! Components shared by several modules.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::grid::{PointId, StationKind, StationQuality};
use super::ids::{ItemId, ModelId, RaceId};
use super::items::WeaponStats;
use super::rigs::MotionProfile;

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

/// How a creature moves: its animation personality (bob, lean, squash, how springy it is).
/// Whoever spawns a creature sets it from `MonsterDef::motion` or `CharacterDef::motion`; the
/// animation module reads it. A creature without it moves with `MotionProfile::DEFAULT`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Motion(pub MotionProfile);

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
/// The game freezes (`PauseState::Frozen`) while any `ModalWindow` exists, in co-op too, so a
/// window stops the game for everyone.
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
