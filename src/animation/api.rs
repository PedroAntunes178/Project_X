//! Procedural animation's public face: the footstep message it sends, the `LootPop` request
//! other modules can put on a dropped item, model part names and its system set.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::grid::Terrain;

/// Put on a dropped item when it appears: it pops out of `from` (world position, e.g. the
/// chest) in a bouncy arc and settles where the entity is.
#[derive(Component, Debug, Clone, Copy)]
pub struct LootPop {
    pub from: Vec3,
}

/// Name of the lid part on chest models.
pub const LID_PART: &str = "Lid";

/// Name of a potion surface part on cauldron models. Without it, mesh primitives whose
/// material is called `Potion` or `PotionBubble` are used (as in `cauldron.glb`).
pub const SURFACE_PART: &str = "Surface";

/// System set of every animation system in `Update`. Other visual systems (e.g. a camera that
/// follows an animated part) can order themselves after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationSystems;

/// A foot touched the ground (sent by `animation` when IK plants a foot). The `audio` module
/// plays a footstep for the terrain under it; others may use it for dust or splashes.
#[derive(Message, Debug, Clone, Copy)]
pub struct FootPlanted {
    pub entity: Entity,
    pub position: Vec3,
    pub terrain: Terrain,
}

/// The visual remains of a dead creature (it collapses and fades out). Visual only: no
/// `Health`, `Faction` or `FloorPos`, so gameplay ignores it. The map's fog of war hides it
/// while no player can see where it lies, like the living monster.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Remains;

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<FootPlanted>();
}
