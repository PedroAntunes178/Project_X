//! The floor while it is being built: the real `FloorGrid` plus what the generator knows about
//! it (rooms, walkways, points that must stay as they are).
//!
//! Every step works directly on the grid's point graph: a point's neighbours are the points it
//! shares a quad edge with (3 to 6 of them on the hex-derived grid), and distances are
//! measured between point positions. Nothing here assumes rows or columns.
//!
//! Points are handled as plain `usize` indices while building (the same numbers as
//! `PointId(i as u32)`), which keeps the generator code short.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};

use super::api::{FloorLayout, PlacedStructure, RoomInfo, RoomRole};

/// A room: a set of points with a role (see `RoomRole`).
#[derive(Debug, Clone)]
pub struct Room {
    pub role: RoomRole,
    /// The point walkways aim for (for most rooms, the one nearest the room's middle).
    pub centre: usize,
    pub points: Vec<usize>,
    /// Height level of the room's floor.
    pub level: u8,
    /// Where walkways attach: the centre, or a boss arena's entrances.
    pub anchors: Vec<usize>,
    /// Locked and secret rooms: the single door point (`LockedDoor` / `SecretWall`).
    pub door: Option<usize>,
    /// How many walkways end in this room (1 = a dead end).
    pub links: usize,
}

impl Room {
    /// Sealed rooms are never crossed by other walkways: locked and secret rooms (one door)
    /// and boss arenas (entered at their entrances).
    pub fn is_sealed(&self) -> bool {
        matches!(
            self.role,
            RoomRole::Locked | RoomRole::Secret | RoomRole::Arena
        )
    }

    /// Locked and secret rooms: reached through one door only.
    pub fn has_door(&self) -> bool {
        matches!(self.role, RoomRole::Locked | RoomRole::Secret)
    }
}

pub struct Layout {
    pub grid: FloorGrid,
    pub rooms: Vec<Room>,
    /// The room each point belongs to.
    pub room_of: Vec<Option<usize>>,
    /// Points on a walkway (paths between rooms, bridges, fords, ramps).
    pub walkway: Vec<bool>,
    /// Points later steps must leave alone: hand-made stamps, doors and the walls of sealed
    /// rooms, the stairs.
    pub reserved: Vec<bool>,
    /// Points on the hexagon's outline: always abyss.
    pub outline: Vec<bool>,
    /// What lies between the islands (`LayoutRules::separator`): deep liquid, rock or void.
    /// Abyss (`Void`) unless the floor's generator says otherwise.
    pub separator: Terrain,
    /// Points of the separator: the sea around and between the islands, and the dips inside
    /// them. Bridges and fords built over it stay in it (they aren't land).
    pub sea: Vec<bool>,
    /// Building footprints (cities, hub): groups of points kept free for buildings.
    pub footprints: Vec<Vec<usize>>,
    /// Buildings placed so far (`structures.rs`).
    pub structures: Vec<PlacedStructure>,
    /// Highest height level on this floor (0 = flat).
    pub max_level: u8,
}

impl Layout {
    /// Wraps a fresh grid (every point `Void`).
    pub fn new(grid: FloorGrid, max_level: u8) -> Self {
        let len = grid.len();
        // A point on the outline of the grid touches fewer quads than it has neighbours (the
        // quads are missing on the outside).
        let mut quads_at = vec![0usize; len];
        for quad in &grid.quads {
            for corner in quad {
                quads_at[corner.index()] += 1;
            }
        }
        let outline = (0..len)
            .map(|i| quads_at[i] < grid.neighbors[i].len())
            .collect();
        Self {
            grid,
            rooms: Vec::new(),
            room_of: vec![None; len],
            walkway: vec![false; len],
            reserved: vec![false; len],
            outline,
            separator: Terrain::Void,
            sea: vec![false; len],
            footprints: Vec::new(),
            structures: Vec::new(),
            max_level,
        }
    }

    pub fn len(&self) -> usize {
        self.grid.len()
    }

    pub fn pos(&self, i: usize) -> Vec2 {
        self.grid.points[i].pos
    }

    pub fn terrain(&self, i: usize) -> Terrain {
        self.grid.points[i].terrain
    }

    pub fn height(&self, i: usize) -> u8 {
        self.grid.points[i].height
    }

    pub fn set(&mut self, i: usize, terrain: Terrain, height: u8) {
        let point = &mut self.grid.points[i];
        point.terrain = terrain;
        point.height = height;
    }

    pub fn set_terrain(&mut self, i: usize, terrain: Terrain) {
        self.grid.points[i].terrain = terrain;
    }

    pub fn is_walkable(&self, i: usize) -> bool {
        self.terrain(i).is_walkable()
    }

    /// The points sharing a quad edge with `i`.
    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.grid.neighbors[i].iter().map(|n| n.index())
    }

    /// Straight-line distance between two points, in meters.
    pub fn distance(&self, a: usize, b: usize) -> f32 {
        self.pos(a).distance(self.pos(b))
    }

    /// The point nearest to a position (on the ground plane).
    pub fn nearest(&self, at: Vec2) -> usize {
        self.grid
            .nearest_point(Vec3::new(at.x, 0.0, at.y))
            .map_or(0, PointId::index)
    }

    /// Land: anything that isn't abyss or the separator (nor a bridge or ford over it).
    pub fn is_land(&self, i: usize) -> bool {
        self.terrain(i) != Terrain::Void && !self.sea[i]
    }

    /// Turns a point into the separator, at the lowest level.
    pub fn set_separator(&mut self, i: usize) {
        self.set(i, self.separator, 0);
        self.sea[i] = true;
    }

    /// A room's outline: its points with a neighbour outside the room.
    pub fn perimeter(&self, room: usize) -> Vec<usize> {
        self.rooms[room]
            .points
            .iter()
            .copied()
            .filter(|&p| self.neighbors(p).any(|n| self.room_of[n] != Some(room)))
            .collect()
    }

    /// A room's inside: its points that aren't on its outline.
    pub fn interior(&self, room: usize) -> Vec<usize> {
        self.rooms[room]
            .points
            .iter()
            .copied()
            .filter(|&p| self.neighbors(p).all(|n| self.room_of[n] == Some(room)))
            .collect()
    }

    /// Can you step from `a` to its neighbour `b`, with `passable` deciding which points count
    /// as walkable? Same rule as `FloorGrid::can_step`: same level, or one level apart with a
    /// ramp at either end.
    pub fn step_allowed(&self, a: usize, b: usize, passable: &impl Fn(usize) -> bool) -> bool {
        if !passable(a) || !passable(b) {
            return false;
        }
        match self.height(a).abs_diff(self.height(b)) {
            0 => true,
            1 => self.terrain(a) == Terrain::Ramp || self.terrain(b) == Terrain::Ramp,
            _ => false,
        }
    }

    /// Every point reachable from `start` (`passable` decides which points can be walked on).
    pub fn flood(&self, start: usize, passable: impl Fn(usize) -> bool) -> Vec<bool> {
        let mut seen = vec![false; self.len()];
        if !passable(start) {
            return seen;
        }
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        while let Some(a) = queue.pop_front() {
            for b in self.neighbors(a) {
                if !seen[b] && self.step_allowed(a, b, &passable) {
                    seen[b] = true;
                    queue.push_back(b);
                }
            }
        }
        seen
    }

    /// Points reachable by just walking (no secrets, no keys).
    pub fn reachable_openly(&self, start: usize) -> Vec<bool> {
        self.flood(start, |i| self.is_walkable(i))
    }

    /// Points reachable once every secret is found and every door opened (how the fairness
    /// check explores when all keys are in hand).
    pub fn reachable_with_secrets(&self, start: usize) -> Vec<bool> {
        self.flood(start, |i| {
            self.is_walkable(i)
                || matches!(self.terrain(i), Terrain::SecretWall | Terrain::LockedDoor)
        })
    }

    /// The connected groups of points in `mask` (neighbours along quad edges).
    pub fn components(&self, mask: &[bool]) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.len()];
        let mut groups = Vec::new();
        for start in 0..self.len() {
            if !mask[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut group = vec![start];
            let mut queue = VecDeque::from([start]);
            while let Some(a) = queue.pop_front() {
                for b in self.neighbors(a) {
                    if mask[b] && !seen[b] {
                        seen[b] = true;
                        group.push(b);
                        queue.push_back(b);
                    }
                }
            }
            groups.push(group);
        }
        groups
    }

    /// Steps (along quad edges) from the nearest point of `sources` to every point, and which
    /// source group that was. `groups[i]` lists the points of source group `i`. Points that
    /// `blocked` refuses are never entered. Used for "which room is nearest" (heights).
    pub fn nearest_group(
        &self,
        groups: &[&[usize]],
        blocked: impl Fn(usize) -> bool,
    ) -> Vec<Option<usize>> {
        let mut owner = vec![None; self.len()];
        let mut queue = VecDeque::new();
        for (g, points) in groups.iter().enumerate() {
            for &p in points.iter() {
                if owner[p].is_none() {
                    owner[p] = Some(g);
                    queue.push_back(p);
                }
            }
        }
        while let Some(a) = queue.pop_front() {
            for b in self.neighbors(a) {
                if owner[b].is_none() && !blocked(b) {
                    owner[b] = owner[a];
                    queue.push_back(b);
                }
            }
        }
        owner
    }

    pub fn spawn(&mut self, i: usize, kind: SpawnKind) {
        self.grid.spawns.push(Spawn {
            point: PointId(i as u32),
            kind,
        });
    }

    pub fn has_spawn(&self, i: usize) -> bool {
        self.grid.spawns.iter().any(|s| s.point.index() == i)
    }

    pub fn player_start(&self) -> Option<usize> {
        self.grid
            .spawns
            .iter()
            .find(|s| s.kind == SpawnKind::PlayerStart)
            .map(|s| s.point.index())
    }

    /// The first room with `role`.
    pub fn room_with(&self, role: RoomRole) -> Option<usize> {
        self.rooms.iter().position(|r| r.role == role)
    }

    /// Turns walkable points nobody can reach (even with every secret found and every door
    /// opened) into the separator, drops spawns on them, and turns doors that lead nowhere into
    /// walls.
    /// A last safety net: the steps before it should leave nothing to remove.
    /// Returns how many points were removed.
    pub fn prune_unreachable(&mut self) -> usize {
        let Some(start) = self.player_start() else {
            return 0;
        };
        let reachable = self.reachable_with_secrets(start);
        let mut removed = 0;
        for (i, &reached) in reachable.iter().enumerate() {
            if self.is_walkable(i) && !reached {
                self.set_separator(i);
                self.walkway[i] = false;
                removed += 1;
            }
        }
        for i in 0..self.len() {
            if matches!(self.terrain(i), Terrain::SecretWall | Terrain::LockedDoor)
                && !self.neighbors(i).any(|n| self.is_walkable(n))
            {
                self.set_terrain(i, Terrain::Wall);
            }
        }
        let grid = &mut self.grid;
        grid.spawns
            .retain(|s| grid.points[s.point.index()].terrain.is_walkable());
        removed
    }

    /// The finished floor, and its rooms and walkways for whoever wants to know (the demo,
    /// later the structures task).
    pub fn finish(self) -> (FloorGrid, FloorLayout) {
        let id = |i: usize| PointId(i as u32);
        let info = FloorLayout {
            rooms: self
                .rooms
                .iter()
                .map(|room| RoomInfo {
                    role: room.role,
                    centre: id(room.centre),
                    points: room.points.iter().map(|&p| id(p)).collect(),
                    door: room.door.map(id),
                })
                .collect(),
            walkways: (0..self.len())
                .filter(|&i| self.walkway[i] && self.is_walkable(i))
                .map(id)
                .collect(),
            footprints: self
                .footprints
                .iter()
                .map(|f| f.iter().map(|&p| id(p)).collect())
                .collect(),
            structures: self.structures,
        };
        (self.grid, info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5 × 1 strip of points: `0 - 1 - 2 - 3 - 4`.
    fn strip() -> Layout {
        let mut grid = FloorGrid::lattice(1, 5, 1);
        grid.finish();
        let mut layout = Layout::new(grid, 0);
        for i in 0..5 {
            layout.set(i, Terrain::Ground, 0);
        }
        layout
    }

    #[test]
    fn flood_follows_the_height_rule() {
        let mut layout = strip();
        layout.set(2, Terrain::Ground, 1);
        assert_eq!(
            layout.reachable_openly(0),
            [true, true, false, false, false],
            "a one-level step without a ramp is a cliff"
        );
        layout.set_terrain(2, Terrain::Ramp);
        layout.set(3, Terrain::Ground, 1);
        // 0 and 1 at level 0, the ramp 2 and point 3 at level 1, point 4 back at level 0
        // with no ramp next to it.
        assert_eq!(layout.reachable_openly(0), [true, true, true, true, false]);
    }

    #[test]
    fn pruning_removes_unreachable_pockets() {
        let mut layout = strip();
        layout.set_terrain(2, Terrain::Wall);
        layout.spawn(0, SpawnKind::PlayerStart);
        layout.spawn(4, SpawnKind::Chest { locked: false });
        assert_eq!(layout.prune_unreachable(), 2);
        assert_eq!(layout.terrain(4), Terrain::Void);
        assert_eq!(
            layout.grid.spawns.len(),
            1,
            "the chest on the removed point is gone"
        );
    }
}
