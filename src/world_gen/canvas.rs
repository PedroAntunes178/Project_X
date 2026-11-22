//! The drawing surface the generators paint on before the floor becomes a `FloorGrid`.
//!
//! While a floor is being *built*, it's much easier to think in lattice coordinates: "the point
//! at column `x`, row `z`", "the point to its right". That's exactly what gameplay code must
//! never do (the final grid is distorted and may become more irregular one day), so this
//! convenience stays inside `world_gen`: generators paint terrain, heights and spawns on a
//! `Canvas`, and `into_grid` turns it into the real `FloorGrid` at the very end.
//!
//! Point `i` of the canvas is the same point as `PointId(i)` of the grid it becomes (both use
//! `FloorGrid::lattice` numbering: `i = z * cols + x`).

use std::collections::VecDeque;

use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};

/// The four lattice directions, as `(dx, dz)`.
pub const DIRECTIONS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

#[derive(Debug, Clone)]
pub struct Canvas {
    pub cols: u32,
    pub rows: u32,
    pub terrain: Vec<Terrain>,
    pub height: Vec<u8>,
    /// Spawns, with `point` = canvas index (see the module docs).
    pub spawns: Vec<Spawn>,
}

impl Canvas {
    /// An empty canvas: every point is `Void` at height 0.
    pub fn new(cols: u32, rows: u32) -> Self {
        let len = (cols * rows) as usize;
        Self {
            cols,
            rows,
            terrain: vec![Terrain::Void; len],
            height: vec![0; len],
            spawns: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.terrain.len()
    }

    pub fn index(&self, x: u32, z: u32) -> usize {
        (z * self.cols + x) as usize
    }

    /// `(x, z)` of point `i`.
    pub fn xz(&self, i: usize) -> (u32, u32) {
        (i as u32 % self.cols, i as u32 / self.cols)
    }

    /// The point `steps` lattice steps from `i` in direction `(dx, dz)`, if it's on the canvas.
    pub fn offset(&self, i: usize, (dx, dz): (i32, i32), steps: i32) -> Option<usize> {
        let (x, z) = self.xz(i);
        let (x, z) = (x as i32 + dx * steps, z as i32 + dz * steps);
        let inside = x >= 0 && z >= 0 && x < self.cols as i32 && z < self.rows as i32;
        inside.then(|| self.index(x as u32, z as u32))
    }

    /// The (up to) four points sharing a quad edge with `i`.
    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        DIRECTIONS
            .into_iter()
            .filter_map(move |d| self.offset(i, d, 1))
    }

    /// True for the outermost ring of points. Generators keep it `Void`, so every island has
    /// abyss around it and distortion can keep the border straight.
    pub fn on_border(&self, i: usize) -> bool {
        let (x, z) = self.xz(i);
        x == 0 || z == 0 || x + 1 == self.cols || z + 1 == self.rows
    }

    pub fn is_walkable(&self, i: usize) -> bool {
        self.terrain[i].is_walkable()
    }

    pub fn set(&mut self, i: usize, terrain: Terrain, height: u8) {
        self.terrain[i] = terrain;
        self.height[i] = height;
    }

    /// Distance between two points in lattice steps (straight line, before distortion).
    pub fn distance(&self, a: usize, b: usize) -> f32 {
        let (ax, az) = self.xz(a);
        let (bx, bz) = self.xz(b);
        let (dx, dz) = (ax as f32 - bx as f32, az as f32 - bz as f32);
        (dx * dx + dz * dz).sqrt()
    }

    /// Same height rule as `FloorGrid::can_step`: same level, or one level apart with a ramp
    /// at either end. `passable` decides which points count as walkable.
    pub fn step_allowed(&self, a: usize, b: usize, passable: &impl Fn(usize) -> bool) -> bool {
        if !passable(a) || !passable(b) {
            return false;
        }
        match self.height[a].abs_diff(self.height[b]) {
            0 => true,
            1 => self.terrain[a] == Terrain::Ramp || self.terrain[b] == Terrain::Ramp,
            _ => false,
        }
    }

    /// Every point reachable from `start` (like `FloorGrid::flood_fill`, on the canvas).
    pub fn flood_fill(&self, start: usize, passable: impl Fn(usize) -> bool) -> Vec<bool> {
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
        self.flood_fill(start, |i| self.is_walkable(i))
    }

    /// Points reachable after finding every secret and opening every door (how `validate_floor`
    /// explores once all keys are in hand).
    pub fn reachable_with_secrets(&self, start: usize) -> Vec<bool> {
        self.flood_fill(start, |i| {
            self.is_walkable(i)
                || matches!(self.terrain[i], Terrain::SecretWall | Terrain::LockedDoor)
        })
    }

    pub fn has_spawn(&self, i: usize) -> bool {
        self.spawns.iter().any(|s| s.point.index() == i)
    }

    pub fn spawn(&mut self, i: usize, kind: SpawnKind) {
        self.spawns.push(Spawn {
            point: PointId(i as u32),
            kind,
        });
    }

    pub fn player_start(&self) -> Option<usize> {
        self.spawns
            .iter()
            .find(|s| s.kind == SpawnKind::PlayerStart)
            .map(|s| s.point.index())
    }

    /// Turns walkable points nobody can ever reach into `Void`, so the floor passes the fairness
    /// check even if a generator step left an unreachable pocket (a plateau without a ramp, a
    /// zone whose crossing failed). Spawns on removed points are dropped too.
    /// Returns how many points were removed.
    pub fn prune_unreachable(&mut self) -> usize {
        let Some(start) = self.player_start() else {
            return 0;
        };
        let reachable = self.reachable_with_secrets(start);
        let mut removed = 0;
        for (i, &reached) in reachable.iter().enumerate() {
            if self.is_walkable(i) && !reached {
                self.set(i, Terrain::Void, 0);
                removed += 1;
            }
        }
        // Doors and secret walls that lead nowhere would be confusing: make them plain walls.
        for i in 0..self.len() {
            if matches!(self.terrain[i], Terrain::SecretWall | Terrain::LockedDoor)
                && !self.neighbors(i).any(|n| self.is_walkable(n))
            {
                self.terrain[i] = Terrain::Wall;
            }
        }
        self.spawns
            .retain(|s| self.terrain[s.point.index()].is_walkable());
        removed
    }

    /// Builds the real `FloorGrid`: same points, terrain, heights and spawns, laid out on a
    /// lattice. The caller distorts it and calls `finish` (see `distort::distort`).
    pub fn into_grid(self, depth: u32) -> FloorGrid {
        let mut grid = FloorGrid::lattice(depth, self.cols, self.rows);
        for (i, point) in grid.points.iter_mut().enumerate() {
            point.terrain = self.terrain[i];
            point.height = self.height[i];
        }
        grid.spawns = self.spawns;
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_stay_on_the_canvas() {
        let c = Canvas::new(4, 3);
        assert_eq!(c.offset(c.index(0, 0), (-1, 0), 1), None);
        assert_eq!(c.offset(c.index(0, 0), (1, 0), 3), Some(c.index(3, 0)));
        assert_eq!(c.offset(c.index(3, 2), (0, 1), 1), None);
        assert_eq!(c.neighbors(c.index(1, 1)).count(), 4);
        assert_eq!(c.neighbors(c.index(0, 0)).count(), 2);
    }

    #[test]
    fn pruning_removes_unreachable_pockets() {
        let mut c = Canvas::new(5, 1);
        // . . # . .   (start on the left: the right pair can't be reached)
        for x in [0, 1, 3, 4] {
            c.set(x, Terrain::Ground, 0);
        }
        c.set(2, Terrain::Wall, 0);
        c.spawn(0, SpawnKind::PlayerStart);
        c.spawn(4, SpawnKind::Chest { locked: false });
        assert_eq!(c.prune_unreachable(), 2);
        assert_eq!(c.terrain[4], Terrain::Void);
        assert_eq!(c.spawns.len(), 1, "the chest on the removed point is gone");
    }
}
