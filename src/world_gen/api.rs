//! World generation's public face: the requests to change floor, the `Stairs` marker, the
//! floor's rooms and walkways (`FloorLayout`) and `generate_floor` (for tests that need a real
//! floor).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::grid::PointId;
use crate::core::ids::StructureId;
use crate::core::structures::WallSlot;

pub use super::generate_floor;

/// The systems (in `Update`) that read floor requests and build the new floor, which then sends
/// `FloorGenerated`. Systems that react to a new floor in the same frame order `.after` it
/// (the player module places the players).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FloorBuildSystems;

/// The stairs down to the next floor. The `chests` module handles clicks on them: it checks the
/// Tower Key on floor 0 and sends `DescendRequested`.
#[derive(Component, Debug, Default, Reflect)]
pub struct Stairs;

/// A player used the stairs: go one floor down.
#[derive(Message, Debug, Clone, Copy)]
pub struct DescendRequested;

/// Go to a specific floor (Returning Feather -> last city, resuming a save...).
#[derive(Message, Debug, Clone, Copy)]
pub struct TravelRequested {
    pub depth: u32,
}

/// What a room is for. Rooms are where things happen; walkways connect them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum RoomRole {
    /// Where the player arrives.
    Start,
    /// Holds the stairs down: usually the room farthest from the start.
    Stairs,
    /// A dead end with chests (and the Gold-Key chest, if the floor has one).
    Treasure,
    /// Behind a `LockedDoor`; the Iron Key lies somewhere in the open part of the floor.
    Locked,
    /// Behind a `SecretWall`.
    Secret,
    /// More monsters, and the floor's mini-boss.
    Lair,
    /// Field stations (an old cauldron, a rune stone) or a campfire.
    Station,
    /// An ordinary room: a few monsters and plants.
    Plain,
    /// The boss's hand-made arena (boss floors).
    Arena,
    /// A hand-made floor (hub, cities) is one big room.
    Town,
}

/// One room of the current floor.
#[derive(Debug, Clone, PartialEq, Reflect)]
pub struct RoomInfo {
    pub role: RoomRole,
    /// The point walkways aim for.
    pub centre: PointId,
    pub points: Vec<PointId>,
    /// Locked and secret rooms: their only way in.
    pub door: Option<PointId>,
}

/// The current floor's rooms, walkways and building footprints: how `world_gen` thought about
/// the floor while building it. Inserted next to the `FloorGrid` resource (empty if another
/// floor generator is registered). Gameplay doesn't need it; it's for the demo, the map and
/// later tasks (buildings on the footprints).
#[derive(Resource, Debug, Clone, Default, Reflect)]
pub struct FloorLayout {
    pub rooms: Vec<RoomInfo>,
    /// Walkable points on walkways (paths, bridges, fords, ramps between rooms).
    pub walkways: Vec<PointId>,
    /// Hub and cities: groups of points reserved for buildings (the buildings standing on them
    /// are in `structures`).
    pub footprints: Vec<Vec<PointId>>,
    /// The buildings on this floor (see `core::structures`).
    pub structures: Vec<PlacedStructure>,
}

/// A structure standing on the current floor: where it is and which grid points it covers.
/// `world_gen` fits the grid to its walls: the points on its wall lines are `BuildingWall`
/// (or walkable in the doorway and gaps), the points inside are walkable ground.
#[derive(Debug, Clone, PartialEq, Reflect)]
pub struct PlacedStructure {
    pub id: StructureId,
    /// Kept (safe zones) or abandoned.
    pub kept: bool,
    /// The middle of the building (world x, z).
    pub centre: Vec2,
    /// Height level of its floor.
    pub level: u8,
    /// Turn around Y from the building's own space into the world (a multiple of 90°).
    pub angle: f32,
    /// Its outline as built: an abandoned building's walls may have broken down into gaps.
    pub walls: Vec<WallSlot>,
    /// Walkable points inside the walls (furniture points are in `furniture`).
    pub inside: Vec<PointId>,
    /// Points on the wall lines (walls, the doorway, gaps).
    pub outline: Vec<PointId>,
    /// The point in the doorway.
    pub door: PointId,
    /// Where the building's NPC stands (`N` in the layout), if it has one.
    pub npc_spot: Option<PointId>,
    /// Points under blocking furniture (`Terrain::Furniture`).
    pub furniture: Vec<PointId>,
}

impl PlacedStructure {
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.angle)
    }

    /// A position in the building's own space (x, z; origin at its centre) in the world.
    pub fn to_world(&self, local: Vec2) -> Vec2 {
        to_world(self.centre, self.angle, local)
    }

    /// A world position (x, z) in the building's own space.
    pub fn to_local(&self, world: Vec2) -> Vec2 {
        let turned = self.rotation().inverse()
            * Vec3::new(world.x - self.centre.x, 0.0, world.y - self.centre.y);
        Vec2::new(turned.x, turned.z)
    }

    /// A direction in the building's own space (x, z), in the world.
    pub fn direction_to_world(&self, local: Vec2) -> Vec2 {
        let turned = self.rotation() * Vec3::new(local.x, 0.0, local.y);
        Vec2::new(turned.x, turned.z)
    }
}

/// `PlacedStructure::to_world` for a building that isn't built yet.
pub fn to_world(centre: Vec2, angle: f32, local: Vec2) -> Vec2 {
    let turned = Quat::from_rotation_y(angle) * Vec3::new(local.x, 0.0, local.y);
    centre + Vec2::new(turned.x, turned.z)
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<DescendRequested>();
    app.add_message::<TravelRequested>();
}
