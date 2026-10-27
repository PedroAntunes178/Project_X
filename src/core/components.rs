//! Components shared by several modules.

use bevy::prelude::*;

/// Marks a player-controlled character. Query with `With<Player>` and loop,
/// so co-op (several players) works later without rewrites.
#[derive(Component, Debug, Default)]
pub struct Player;

#[derive(Component, Debug, Clone, Copy)]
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
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Faction {
    Player,
    /// Attacks players on sight.
    Hostile,
    /// Never attacks; can be hunted for resources (tutorial-floor creatures).
    Passive,
}

/// Character/creature level. Used for XP scaling (see `difficulty::xp_scale`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level(pub u32);

/// Integer tile coordinate on the floor grid (x, z in world space).
/// World position of a tile = `Vec3::new(x as f32 * TILE_SIZE, 0.0, y as f32 * TILE_SIZE)`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct GridPos(pub IVec2);

/// Size of one floor tile in world units.
pub const TILE_SIZE: f32 = 1.0;

/// Kinds of harvestable resource nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Tree,
    Rock,
    CopperVein,
    HerbPatch,
}

/// A resource node that can be harvested `remaining` more times before it is depleted.
#[derive(Component, Debug, Clone, Copy)]
pub struct Harvestable {
    pub node: NodeKind,
    pub remaining: u32,
}

/// Something the player can interact with (chest, crafting station, stairs, resource node...).
/// `radius` is how close the player must be, in world units.
#[derive(Component, Debug, Clone, Copy)]
pub struct Interactable {
    pub radius: f32,
}

/// The stairs down to the next floor. Interacting sends `DescendRequested`.
#[derive(Component, Debug, Default)]
pub struct Stairs;

/// The weapon an entity attacks with. Players and monsters both use this,
/// so the combat module can resolve every attack the same way.
#[derive(Component, Debug, Clone, Copy)]
pub struct Weapon {
    pub kind: super::states::WeaponKind,
    pub damage: f32,
    /// Seconds between attacks.
    pub cooldown: f32,
    /// Reach in world units (melee) or max travel distance (projectiles).
    pub range: f32,
}

/// Flat damage reduction from equipped armor. Set by the inventory module, read by combat.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Armor(pub f32);
