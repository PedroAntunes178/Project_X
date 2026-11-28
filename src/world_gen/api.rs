//! World generation's public face: the requests to change floor, the `Stairs` marker, the
//! floor's rooms and walkways (`FloorLayout`) and `generate_floor` (for tests that need a real
//! floor).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::grid::PointId;

pub use super::generate_floor;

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
    /// Hub and cities: groups of points reserved for buildings (walls for now).
    pub footprints: Vec<Vec<PointId>>,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<DescendRequested>();
    app.add_message::<TravelRequested>();
}
