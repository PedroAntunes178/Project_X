//! The floor as an irregular grid of points, plus the shared algorithms on it:
//! walkability, line of sight, A* path-finding and the floor fairness check.
//!
//! ## Points and quads (the "dual grid")
//! A floor is a mesh of **points** connected into **quads** (four-sided cells). The quads are
//! irregular (see `grid/hex.rs` and `examples/terrain_prototype.rs`).
//!
//! - **Points carry the gameplay data**: height level and terrain kind. Players, monsters, chests
//!   and plants stand on points; paths go from point to point.
//! - **Quads carry the visuals**: `world_gen` picks a Blender block for each quad from its four
//!   corner points and bends it into the quad's shape.
//!
//! Real floors use the **hex-derived grid** (`FloorGrid::hex_quads`, see `grid/hex.rs`):
//! Townscaper's irregular quads, where 3 to 6 quads meet at a point. `FloorGrid::lattice` (a
//! plain square grid) is still there for tests and demos.
//!
//! Code outside `world_gen` should never assume a regular layout: use `neighbors`, `steps`,
//! `nearest_point` and the positions stored on each point, never `(x, y)` arithmetic, and never
//! assume a point has four neighbours.
//!
//! `world_gen` builds a `FloorGrid` for each floor and inserts it as a resource.
//! Player movement, monster AI, the map and fog of war all read it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::{ItemId, MonsterId};
use super::items::KeyKind;

mod hex;
pub use hex::{HEX_TRIANGLE_SIDE, quad_is_convex};

/// Distance between neighbouring points, in meters (on average: the grid is irregular).
pub const POINT_SPACING: f32 = 2.0;
/// Height of one terrain level in meters (a cliff between two neighbouring levels).
pub const LAYER_HEIGHT: f32 = 1.6;

/// Index of a point in its `FloorGrid`. Stable for a given seed, so `FloorMemory` and spawns
/// can refer to it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect, Serialize, Deserialize,
)]
pub struct PointId(pub u32);

impl PointId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What is at a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum Terrain {
    /// No ground: the abyss around the island, or a chasm. Blocks movement, not sight.
    Void,
    Ground,
    /// Ground that connects to neighbours one level higher or lower (stairs, slopes).
    Ramp,
    /// Shallow liquid (a ford): walkable, slows movement.
    ShallowLiquid,
    /// Deep liquid: rivers and lakes. Blocks movement, not sight. What it looks like depends on
    /// the biome: water in forests, magma in volcanoes, corrupted data in cyber biomes...
    Liquid,
    /// Walkable crossing over a liquid or a chasm, at the height of its banks.
    Bridge,
    /// Ruin walls, rock pillars, dense trees. Blocks movement and sight.
    Wall,
    /// Looks like a wall (with a subtle hint) until found; then it becomes `Ground`.
    SecretWall,
    /// Needs an Iron Key from this floor; then it becomes an `OpenDoor`.
    LockedDoor,
    /// A door standing open (an unlocked `LockedDoor`, or a doorway that was never locked):
    /// walkable like `Ground`, doesn't block sight. The terrain draws the open door in its frame.
    OpenDoor,
    StairsDown,
    /// A building's wall (see `core::structures`): blocks movement and sight like `Wall`, but
    /// the terrain draws plain ground under it; the building's own wall pieces stand on it.
    BuildingWall,
    /// Furniture inside a building (a bed, a table, a bar): blocks movement but not sight. The
    /// terrain draws plain ground; the building draws the furniture.
    Furniture,
}

impl Terrain {
    pub fn is_walkable(self) -> bool {
        matches!(
            self,
            Terrain::Ground
                | Terrain::Ramp
                | Terrain::ShallowLiquid
                | Terrain::Bridge
                | Terrain::OpenDoor
                | Terrain::StairsDown
        )
    }

    pub fn blocks_sight(self) -> bool {
        matches!(
            self,
            Terrain::Wall | Terrain::SecretWall | Terrain::LockedDoor | Terrain::BuildingWall
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct FloorPoint {
    /// Position on the ground plane (world x, z).
    pub pos: Vec2,
    /// Height level. World height = `height * LAYER_HEIGHT`.
    pub height: u8,
    pub terrain: Terrain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum StationKind {
    /// Potion making.
    Cauldron,
    /// Cooking (can appear anywhere).
    Campfire,
    /// Rune inscribing.
    RuneDesk,
}

/// City stations (hub and cities, always there) are better than field stations found on some
/// normal floors (an "ancient rune stone", an "abandoned cauldron").
/// See `difficulty::FIELD_*` for the chances and penalties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum StationQuality {
    City,
    Field,
}

/// What `world_gen` wants spawned on a point. Other modules spawn the actual entities.
/// (Not saved: floors are rebuilt from the seed.)
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub enum SpawnKind {
    PlayerStart,
    Key(KeyKind),
    Chest {
        locked: bool,
    },
    Gatherable(ItemId),
    Monster(MonsterId),
    /// NPC by name: use the constants in `grid::npc` (a typo would silently spawn nobody).
    Npc(&'static str),
    Station {
        kind: StationKind,
        quality: StationQuality,
    },
}

/// NPC names used in `SpawnKind::Npc`. World generation places them; the `npcs` module spawns
/// and runs them.
pub mod npc {
    pub const GREETER: &str = "greeter";
    pub const MERCHANT: &str = "merchant";
    pub const HEALER: &str = "healer";
    pub const RUNE_TEACHER: &str = "rune_teacher";
    pub const TAVERN_KEEPER: &str = "tavern_keeper";
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Spawn {
    pub point: PointId,
    pub kind: SpawnKind,
}

/// A diagonal move across a quad, and the two quad corners it passes between.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Diagonal {
    to: PointId,
    sides: [PointId; 2],
}

#[derive(Resource, Debug, Clone, Reflect)]
#[reflect(from_reflect = false)]
pub struct FloorGrid {
    pub depth: u32,
    pub points: Vec<FloorPoint>,
    /// Points sharing a quad edge with each point (indexed like `points`).
    pub neighbors: Vec<Vec<PointId>>,
    /// The quads, corners in the block order: 0 = (-x, -z), 1 = (+x, -z), 2 = (+x, +z),
    /// 3 = (-x, +z) in the block's own space (counter-clockwise seen from below, i.e. the same
    /// order as `tools/blender/terrain_blocks.py`).
    pub quads: Vec<[PointId; 4]>,
    /// Spawn points. Their index is stable for a given seed, so `FloorMemory` can refer to them.
    pub spawns: Vec<Spawn>,
    /// Built by `finish`.
    #[reflect(ignore)]
    diagonals: Vec<Vec<Diagonal>>,
    #[reflect(ignore)]
    buckets: HashMap<(i32, i32), Vec<PointId>>,
    /// Quads touching each point (indices into `quads`), for `ground_height`.
    #[reflect(ignore)]
    point_quads: Vec<Vec<u32>>,
}

impl FloorGrid {
    /// A regular grid of `columns × rows` points (all `Void`, height 0), centred on the origin.
    ///
    /// This is a convenient starting point for generators (and tests): change terrain and
    /// heights, move points around to distort the grid, then call `finish`.
    pub fn lattice(depth: u32, columns: u32, rows: u32) -> Self {
        let half = Vec2::new(columns as f32 - 1.0, rows as f32 - 1.0) * POINT_SPACING / 2.0;
        let id = |x: u32, z: u32| PointId(z * columns + x);

        let mut points = Vec::new();
        let mut neighbors = Vec::new();
        for z in 0..rows {
            for x in 0..columns {
                points.push(FloorPoint {
                    pos: Vec2::new(x as f32, z as f32) * POINT_SPACING - half,
                    height: 0,
                    terrain: Terrain::Void,
                });
                let mut around = Vec::new();
                if x > 0 {
                    around.push(id(x - 1, z));
                }
                if x + 1 < columns {
                    around.push(id(x + 1, z));
                }
                if z > 0 {
                    around.push(id(x, z - 1));
                }
                if z + 1 < rows {
                    around.push(id(x, z + 1));
                }
                neighbors.push(around);
            }
        }
        let mut quads = Vec::new();
        for z in 0..rows.saturating_sub(1) {
            for x in 0..columns.saturating_sub(1) {
                quads.push([id(x, z), id(x + 1, z), id(x + 1, z + 1), id(x, z + 1)]);
            }
        }

        let mut grid = Self {
            depth,
            points,
            neighbors,
            quads,
            spawns: Vec::new(),
            diagonals: Vec::new(),
            buckets: HashMap::new(),
            point_quads: Vec::new(),
        };
        grid.finish();
        grid
    }

    /// The id of point `(x, z)` in a grid made by `lattice(_, columns, _)`.
    /// Only meaningful while building a lattice; gameplay code must not use it.
    pub fn lattice_id(columns: u32, x: u32, z: u32) -> PointId {
        PointId(z * columns + x)
    }

    /// Rebuilds the derived data (diagonal moves, the lookup used by `nearest_point`).
    /// Call it after moving points or changing `neighbors` / `quads`.
    pub fn finish(&mut self) {
        self.diagonals = vec![Vec::new(); self.points.len()];
        for quad in &self.quads {
            for i in 0..4 {
                let (from, to) = (quad[i], quad[(i + 2) % 4]);
                let sides = [quad[(i + 1) % 4], quad[(i + 3) % 4]];
                self.diagonals[from.index()].push(Diagonal { to, sides });
            }
        }
        self.point_quads = vec![Vec::new(); self.points.len()];
        for (q, quad) in self.quads.iter().enumerate() {
            for corner in quad {
                self.point_quads[corner.index()].push(q as u32);
            }
        }
        self.buckets.clear();
        for (i, point) in self.points.iter().enumerate() {
            self.buckets
                .entry(bucket(point.pos))
                .or_default()
                .push(PointId(i as u32));
        }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = PointId> + '_ {
        (0..self.points.len() as u32).map(PointId)
    }

    pub fn point(&self, id: PointId) -> &FloorPoint {
        &self.points[id.index()]
    }

    pub fn point_mut(&mut self, id: PointId) -> &mut FloorPoint {
        &mut self.points[id.index()]
    }

    pub fn terrain(&self, id: PointId) -> Terrain {
        self.points[id.index()].terrain
    }

    pub fn is_walkable(&self, id: PointId) -> bool {
        self.terrain(id).is_walkable()
    }

    /// World position of a point (on top of its terrain).
    pub fn world_pos(&self, id: PointId) -> Vec3 {
        let p = self.point(id);
        Vec3::new(p.pos.x, p.height as f32 * LAYER_HEIGHT, p.pos.y)
    }

    /// The point closest to a world position (ignoring height), e.g. where the player clicked.
    pub fn nearest_point(&self, world: Vec3) -> Option<PointId> {
        let target = Vec2::new(world.x, world.z);
        let (bx, bz) = bucket(target);
        (-2..=2)
            .flat_map(|dx| (-2..=2).map(move |dz| (bx + dx, bz + dz)))
            .filter_map(|key| self.buckets.get(&key))
            .flatten()
            .copied()
            .min_by(|a, b| {
                let da = self.point(*a).pos.distance_squared(target);
                let db = self.point(*b).pos.distance_squared(target);
                da.total_cmp(&db)
            })
    }

    /// Height of the ground surface (world y) at any position on the floor, for things that
    /// must touch the ground between points: IK feet, dropped loot, projectiles hitting the floor.
    ///
    /// It matches how the terrain is built: inside a ramp's quads (`is_slope_quad`) the ground
    /// slopes smoothly (bilinear, the same mapping the terrain blocks are bent with); elsewhere
    /// the height is the highest layer
    /// whose outline covers the spot (`cell_covered`: square quarters with rounded outer and
    /// inner corners), like the dual-grid blocks. Over the island's edge there is no ground.
    /// Just outside the quads it uses the nearest point's height. `None` means there is no floor
    /// here (over the abyss, or far off the island).
    pub fn ground_height(&self, world: Vec3) -> Option<f32> {
        let target = Vec2::new(world.x, world.z);
        let nearest = self.nearest_point(world)?;
        let height_of = |id: PointId| self.point(id).height as f32 * LAYER_HEIGHT;

        // The quad under the position is almost always one touching the nearest point;
        // otherwise look at the quads of its neighbours.
        let candidates = self.point_quads[nearest.index()].iter().chain(
            self.neighbors[nearest.index()]
                .iter()
                .flat_map(|n| &self.point_quads[n.index()]),
        );
        for &q in candidates {
            let quad = self.quads[q as usize];
            let corners = quad.map(|id| self.point(id).pos);
            let Some(uv) = inverse_bilinear(target, corners) else {
                continue;
            };
            let terrain = quad.map(|id| self.terrain(id));
            let h = quad.map(height_of);

            // Ramps slope smoothly (bilinear), see `is_slope_quad`.
            if self.is_slope_quad(q as usize) {
                let bottom = h[0] + (h[1] - h[0]) * uv.x;
                let top = h[3] + (h[2] - h[3]) * uv.x;
                return Some(bottom + (top - bottom) * uv.y);
            }

            // Otherwise: the highest layer whose outline (`cell_covered`) covers this spot.
            // Bridges have square planks, so their quads keep square quarters.
            let p = uv - Vec2::splat(0.5);
            let rounded = !terrain.contains(&Terrain::Bridge);
            let levels = quad.map(|id| {
                let point = self.point(id);
                (point.terrain != Terrain::Void).then_some(point.height)
            });
            let top = levels.iter().flatten().copied().max()?;
            for layer in (0..=top).rev() {
                let mask = (0..4).fold(0u8, |mask, i| {
                    let solid = levels[i].is_some_and(|height| height >= layer);
                    mask | (u8::from(solid) << i)
                });
                if mask != 0 && cell_covered(mask, p, rounded) {
                    return Some(layer as f32 * LAYER_HEIGHT);
                }
            }
            return None; // the edge of the island: no ground at this spot
        }
        Some(height_of(nearest))
    }

    /// The neighbour a `Ramp` point leads to, one level up or down: the walkable neighbour on the
    /// other level that lies most directly *away* from the ramp's own level (the ramp's
    /// downhill or uphill direction). `None` for other points, or a ramp with nowhere to lead.
    ///
    /// A ramp point usually sits on the edge of its level, so several neighbours may be one level
    /// away; sloping towards all of them would make a tent. The ramp slopes only towards this one.
    pub fn ramp_partner(&self, ramp: PointId) -> Option<PointId> {
        let point = self.point(ramp);
        if point.terrain != Terrain::Ramp {
            return None;
        }
        let towards = |n: PointId| (self.point(n).pos - point.pos).normalize_or_zero();
        let neighbors = &self.neighbors[ramp.index()];
        // Which way is "away from the ramp's level": opposite to its same-level neighbours.
        let same_level: Vec2 = neighbors
            .iter()
            .filter(|&&n| self.terrain(n) != Terrain::Void && self.point(n).height == point.height)
            .map(|&n| towards(n))
            .sum();
        let away = -same_level.normalize_or_zero();
        neighbors
            .iter()
            .copied()
            .filter(|&n| self.point(n).height != point.height && self.can_step(ramp, n))
            // The best-aligned one; on a tie the lower id, so the choice never depends on order.
            .max_by(|&a, &b| {
                towards(a)
                    .dot(away)
                    .total_cmp(&towards(b).dot(away))
                    .then(b.cmp(&a))
            })
    }

    /// Is quad `quad` (an index into `quads`) a smooth slope rather than a stepped block?
    ///
    /// A ramp slopes in the quads on both sides of the edge between the ramp point and its
    /// `ramp_partner`: one smooth strip from one level to the other. Every other quad is stepped,
    /// with its cliff on the quad's middle lines. Slopes need four solid corners one level
    /// apart at most: no abyss, liquid or bridge corner (those quads are drawn as blocks).
    ///
    /// `ground_height` and the terrain mesher both use this, so they always agree.
    pub fn is_slope_quad(&self, quad: usize) -> bool {
        let corners = self.quads[quad];
        if !corners.iter().any(|&c| self.terrain(c) == Terrain::Ramp) {
            return false;
        }
        let solid = corners.iter().all(|&c| {
            matches!(
                self.terrain(c),
                Terrain::Ground
                    | Terrain::Ramp
                    | Terrain::Wall
                    | Terrain::SecretWall
                    | Terrain::LockedDoor
                    | Terrain::StairsDown
                    | Terrain::BuildingWall
                    | Terrain::Furniture
            )
        });
        let heights = corners.map(|c| self.point(c).height);
        let (low, high) = (heights.iter().min(), heights.iter().max());
        if !solid || high.zip(low).is_none_or(|(h, l)| h - l != 1) {
            return false;
        }
        (0..4).any(|k| {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            self.ramp_partner(a) == Some(b) || self.ramp_partner(b) == Some(a)
        })
    }

    /// Ids of all points with this terrain.
    pub fn points_with(&self, terrain: Terrain) -> impl Iterator<Item = PointId> + '_ {
        self.ids().filter(move |&id| self.terrain(id) == terrain)
    }

    /// Can you walk directly from `a` to its neighbour `b`? Both must be walkable, on the same
    /// level, or one level apart with a ramp at either end.
    pub fn can_step(&self, a: PointId, b: PointId) -> bool {
        step_allowed(self, a, b, &|id| self.is_walkable(id))
    }

    /// Where you can walk from `a`, with the cost (distance) of each step. Includes diagonal
    /// moves across a quad when both of the quad's other corners are walkable too.
    pub fn steps(&self, a: PointId) -> impl Iterator<Item = (PointId, f32)> + '_ {
        let straight = self.neighbors[a.index()]
            .iter()
            .copied()
            .filter(move |&b| self.can_step(a, b));
        let diagonal = self.diagonals[a.index()]
            .iter()
            .filter(move |d| {
                self.can_step(a, d.to) && d.sides.iter().all(|&side| self.can_step(a, side))
            })
            .map(|d| d.to);
        straight
            .chain(diagonal)
            .map(move |b| (b, self.point(a).pos.distance(self.point(b).pos)))
    }

    /// Shortest walkable path from `start` to `goal` (A*). Returns the points after `start`,
    /// ending at `goal`; `None` if unreachable.
    pub fn find_path(&self, start: PointId, goal: PointId) -> Option<Vec<PointId>> {
        if !self.is_walkable(goal) {
            return None;
        }
        let goal_pos = self.point(goal).pos;
        // The heap needs a total order, so costs are kept in millimeters as integers.
        let mm = |meters: f32| (meters * 1000.0) as u64;
        let heuristic = |id: PointId| mm(self.point(id).pos.distance(goal_pos));

        let mut open = BinaryHeap::from([Reverse((heuristic(start), start))]);
        let mut came_from: HashMap<PointId, PointId> = HashMap::new();
        let mut cost: HashMap<PointId, u64> = HashMap::from([(start, 0)]);

        while let Some(Reverse((_, current))) = open.pop() {
            if current == goal {
                let mut path = vec![goal];
                let mut node = goal;
                while let Some(&previous) = came_from.get(&node) {
                    if previous == start {
                        break;
                    }
                    path.push(previous);
                    node = previous;
                }
                path.reverse();
                return Some(path);
            }
            for (next, step) in self.steps(current) {
                let new_cost = cost[&current] + mm(step);
                if cost.get(&next).is_none_or(|&c| new_cost < c) {
                    cost.insert(next, new_cost);
                    came_from.insert(next, current);
                    open.push(Reverse((new_cost + heuristic(next), next)));
                }
            }
        }
        None
    }

    /// True if nothing blocks sight between points `a` and `b`: no wall-like terrain and no
    /// ground higher than both ends. Samples the straight line between them.
    pub fn line_of_sight(&self, a: PointId, b: PointId) -> bool {
        let (pa, pb) = (self.point(a), self.point(b));
        let eye = pa.height.max(pb.height);
        let length = pa.pos.distance(pb.pos);
        let samples = (length / (POINT_SPACING * 0.25)).ceil() as usize;
        (1..samples).all(|i| {
            let t = i as f32 / samples as f32;
            let at = pa.pos.lerp(pb.pos, t);
            match self.nearest_point(Vec3::new(at.x, 0.0, at.y)) {
                Some(id) if id == a || id == b => true,
                Some(id) => {
                    let p = self.point(id);
                    !p.terrain.blocks_sight() && p.height <= eye
                }
                None => true,
            }
        })
    }

    /// All points reachable from `start` with steps allowed by `walkable` (plus the height rule).
    pub fn flood_fill(
        &self,
        start: PointId,
        walkable: impl Fn(PointId) -> bool,
    ) -> HashSet<PointId> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(a) = queue.pop_front() {
            for &b in &self.neighbors[a.index()] {
                if !seen.contains(&b) && step_allowed(self, a, b, &walkable) {
                    seen.insert(b);
                    queue.push_back(b);
                }
            }
        }
        seen
    }
}

/// Lookup cell for `nearest_point`.
/// The corners of a dual-grid cell in block space (x, z), in corner order: 0 = (-x, -z),
/// 1 = (+x, -z), 2 = (+x, +z), 3 = (-x, +z). The cell is 1 × 1, centred on the origin.
pub const CELL_CORNERS: [Vec2; 4] = [
    Vec2::new(-0.5, -0.5),
    Vec2::new(0.5, -0.5),
    Vec2::new(0.5, 0.5),
    Vec2::new(-0.5, 0.5),
];

/// Radius of the rounded corners, in cells. Half a cell: the arc meets the cell's edges exactly
/// at their middles, at a right angle, so it joins the straight cliff of the next cell smoothly.
pub const CORNER_RADIUS: f32 = 0.5;

/// **The outline rule of the dual grid.** Is block-space point `p` (in the 1 × 1 cell, see
/// `CELL_CORNERS`) covered by ground, when the corners in `mask` (bit `i` = corner `i`) are solid?
///
/// Each solid corner owns the quarter of the cell next to it, with rounded corners:
/// - a solid corner whose two edge neighbours are empty (an *outer* corner) owns a quarter
///   circle of radius `CORNER_RADIUS` instead of the square quarter;
/// - with three solid corners, the empty corner's quarter is ground except for a quarter circle
///   around the empty corner (an *inner* corner);
/// - otherwise quarters are square (straight cliffs on the cell's middle lines).
///
/// On the cell's edges both rules give the same result, so neighbouring cells always line up.
/// With `rounded = false` every quarter is square (used next to bridges, whose planks are square).
///
/// `ground_height` uses this, and the terrain blocks (Blender and code-made) are built to match
/// it, so feet, loot and projectiles meet the ground exactly where it is drawn.
pub fn cell_covered(mask: u8, p: Vec2, rounded: bool) -> bool {
    let solid = |i: usize| mask >> (i % 4) & 1 == 1;
    // The corner whose quarter `p` is in (ties on the middle lines go to the + side).
    let i = match (p.x >= 0.0, p.y >= 0.0) {
        (false, false) => 0,
        (true, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    };
    let near_corner = p.distance(CELL_CORNERS[i]) <= CORNER_RADIUS;
    let neighbours_solid = solid(i + 1) || solid(i + 3);
    if solid(i) {
        // Outer corner: only the quarter circle.
        return !rounded || neighbours_solid || near_corner;
    }
    // Empty corner: ground only for an inner corner, outside its quarter circle.
    rounded && mask.count_ones() == 3 && !near_corner
}

/// Where `p` lies inside the quad `corners` (in block order 0..3), as `(u, v)` in `0..=1`:
/// the inverse of bilinear mapping `corner0 → (0,0)`, `1 → (1,0)`, `2 → (1,1)`, `3 → (0,1)`.
/// `None` if `p` is outside the quad. (Inigo Quilez's closed-form inverse bilinear.)
fn inverse_bilinear(p: Vec2, corners: [Vec2; 4]) -> Option<Vec2> {
    let [a, b, c, d] = corners;
    let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
    let (e, f, g, h) = (b - a, d - a, a - b + c - d, p - a);
    let k2 = cross(g, f);
    let k1 = cross(e, f) + cross(h, g);
    let k0 = cross(h, e);

    // u from v, using whichever axis divides safely.
    let u_for = |v: f32| {
        let (dx, dy) = (e.x + g.x * v, e.y + g.y * v);
        if dx.abs() > dy.abs() {
            (h.x - f.x * v) / dx
        } else {
            (h.y - f.y * v) / dy
        }
    };
    const EPS: f32 = 1e-4;
    let inside = |uv: Vec2| {
        uv.is_finite()
            && uv.cmpge(Vec2::splat(-EPS)).all()
            && uv.cmple(Vec2::splat(1.0 + EPS)).all()
    };

    let candidates = if k2.abs() < 1e-6 {
        // Edges are parallel (e.g. a parallelogram): the equation is linear in v.
        if k1.abs() < 1e-9 {
            return None;
        }
        let v = -k0 / k1;
        [Vec2::new(u_for(v), v), Vec2::NAN]
    } else {
        let w = k1 * k1 - 4.0 * k0 * k2;
        if w < 0.0 {
            return None;
        }
        let w = w.sqrt();
        let v1 = (-k1 - w) / (2.0 * k2);
        let v2 = (-k1 + w) / (2.0 * k2);
        [Vec2::new(u_for(v1), v1), Vec2::new(u_for(v2), v2)]
    };
    candidates
        .into_iter()
        .find(|&uv| inside(uv))
        .map(|uv| uv.clamp(Vec2::ZERO, Vec2::ONE))
}

fn bucket(pos: Vec2) -> (i32, i32) {
    (
        (pos.x / POINT_SPACING).floor() as i32,
        (pos.y / POINT_SPACING).floor() as i32,
    )
}

/// The step rule shared by movement and the fairness check, with a custom walkability test.
fn step_allowed(
    grid: &FloorGrid,
    a: PointId,
    b: PointId,
    walkable: &impl Fn(PointId) -> bool,
) -> bool {
    if !walkable(a) || !walkable(b) {
        return false;
    }
    let (pa, pb) = (grid.point(a), grid.point(b));
    match pa.height.abs_diff(pb.height) {
        0 => true,
        1 => pa.terrain == Terrain::Ramp || pb.terrain == Terrain::Ramp,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloorError {
    NoPlayerStart,
    MultiplePlayerStarts,
    NoStairs,
    /// Stairs exist but can't be reached without secret walls or locked doors.
    StairsBlocked,
    /// A walkable point or spawn can't be reached even after finding every secret and using
    /// every key.
    Unreachable(PointId),
    /// More chests need a Gold Key than there are Gold Keys lying on the floor.
    MissingGoldKey,
}

/// The fairness check every generated floor must pass.
///
/// - exactly one player start;
/// - stairs down (unless `needs_stairs` is false, e.g. the final floor), reachable *without*
///   secret walls or locked doors;
/// - every walkable point and spawn reachable after finding all secrets and using the floor's
///   Iron Keys, where each key must be reachable without the door it opens;
/// - a Gold Key on the floor for every chest that needs one (keys lie on the ground, so they
///   never need a chest opened first).
pub fn validate_floor(grid: &FloorGrid, needs_stairs: bool) -> Result<(), FloorError> {
    let starts: Vec<PointId> = grid
        .spawns
        .iter()
        .filter(|s| s.kind == SpawnKind::PlayerStart)
        .map(|s| s.point)
        .collect();
    let start = match starts.as_slice() {
        [] => return Err(FloorError::NoPlayerStart),
        [one] => *one,
        _ => return Err(FloorError::MultiplePlayerStarts),
    };

    let open_area = grid.flood_fill(start, |id| grid.is_walkable(id));
    if needs_stairs {
        let mut stairs = grid.points_with(Terrain::StairsDown).peekable();
        if stairs.peek().is_none() {
            return Err(FloorError::NoStairs);
        }
        if !stairs.any(|id| open_area.contains(&id)) {
            return Err(FloorError::StairsBlocked);
        }
    }

    // Explore like a player would: secrets count as found, doors open when a key is in hand.
    let mut opened: HashSet<PointId> = HashSet::new();
    let mut taken_keys: HashSet<PointId> = HashSet::new();
    let mut keys_in_hand = 0;
    let reachable = loop {
        let reachable = grid.flood_fill(start, |id| {
            grid.is_walkable(id) || grid.terrain(id) == Terrain::SecretWall || opened.contains(&id)
        });
        for spawn in &grid.spawns {
            if spawn.kind == SpawnKind::Key(KeyKind::Iron)
                && reachable.contains(&spawn.point)
                && taken_keys.insert(spawn.point)
            {
                keys_in_hand += 1;
            }
        }
        let next_door = grid.points_with(Terrain::LockedDoor).find(|door| {
            !opened.contains(door)
                && grid.neighbors[door.index()]
                    .iter()
                    .any(|n| reachable.contains(n))
        });
        match next_door {
            Some(door) if keys_in_hand > 0 => {
                keys_in_hand -= 1;
                opened.insert(door);
            }
            _ => break reachable,
        }
    };

    let must_reach = grid
        .ids()
        .filter(|&id| grid.is_walkable(id))
        .chain(grid.spawns.iter().map(|s| s.point));
    for id in must_reach {
        if !reachable.contains(&id) {
            return Err(FloorError::Unreachable(id));
        }
    }

    let count = |kind: SpawnKind| grid.spawns.iter().filter(|s| s.kind == kind).count();
    if count(SpawnKind::Chest { locked: true }) > count(SpawnKind::Key(KeyKind::Gold)) {
        return Err(FloorError::MissingGoldKey);
    }
    Ok(())
}

/// A function that builds the floor at `depth` for a run. `world_gen` provides it as a
/// `FloorGenerator` resource so `core` can check every floor of a new seed up front.
///
/// It gets read-only access to the `World` to look up content (habitats, boss arenas...).
/// It must stay deterministic: the floor may depend only on the content, the seed and the plan.
pub type FloorGeneratorFn =
    fn(&World, &super::rng::RunRng, &super::tower::TowerPlan, u32) -> FloorGrid;

#[derive(Resource, Clone, Copy)]
pub struct FloorGenerator(pub FloorGeneratorFn);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_and_inner_corners_are_rounded() {
        let at = |x: f32, z: f32| Vec2::new(x, z);
        // One solid corner (0, at -x -z): a quarter circle of radius 0.5 around it.
        assert!(cell_covered(0b0001, at(-0.3, -0.3), true));
        assert!(
            !cell_covered(0b0001, at(-0.05, -0.05), true),
            "outside the arc"
        );
        assert!(
            cell_covered(0b0001, at(-0.05, -0.05), false),
            "square when not rounded"
        );
        // Three solid corners: everything except a quarter circle around the empty corner 2.
        assert!(
            cell_covered(0b1011, at(0.05, 0.05), true),
            "outside the inner arc"
        );
        assert!(!cell_covered(0b1011, at(0.4, 0.4), true));
        // Straight edges (two neighbouring corners) and full cells are unchanged.
        assert!(cell_covered(0b0011, at(0.45, -0.01), true));
        assert!(!cell_covered(0b0011, at(0.45, 0.01), true));
        assert!(cell_covered(0b1111, at(0.0, 0.49), true));
    }

    #[test]
    fn rounded_and_square_rules_agree_on_cell_edges() {
        // Neighbouring cells must line up, so on every edge the rule can't depend on rounding.
        for mask in 1..16u8 {
            for k in 0..=20 {
                let t = k as f32 / 20.0 - 0.5;
                for p in [
                    Vec2::new(t, -0.5),
                    Vec2::new(0.5, t),
                    Vec2::new(t, 0.5),
                    Vec2::new(-0.5, t),
                ] {
                    assert_eq!(
                        cell_covered(mask, p, true),
                        cell_covered(mask, p, false),
                        "mask {mask:04b} at {p}"
                    );
                }
            }
        }
    }

    #[test]
    fn ground_height_rounds_a_lone_high_corner() {
        let mut g = FloorGrid::lattice(1, 2, 2);
        for id in g.ids().collect::<Vec<_>>() {
            g.point_mut(id).terrain = Terrain::Ground;
        }
        let high = FloorGrid::lattice_id(2, 0, 0);
        g.point_mut(high).height = 1;
        g.finish();
        let corner = g.point(high).pos;
        let centre = g.ids().map(|id| g.point(id).pos).sum::<Vec2>() / 4.0;
        // Near the high corner: up; at the cell's centre (outside the arc): down.
        let near = corner.lerp(centre, 0.3);
        assert_eq!(
            g.ground_height(Vec3::new(near.x, 0.0, near.y)),
            Some(LAYER_HEIGHT)
        );
        assert_eq!(
            g.ground_height(Vec3::new(centre.x, 0.0, centre.y)),
            Some(0.0)
        );
    }

    #[test]
    fn inverse_bilinear_round_trips_on_distorted_quads() {
        let corners = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.3, -0.4),
            Vec2::new(2.0, 1.9),
            Vec2::new(-0.3, 2.2),
        ];
        let forward = |uv: Vec2| {
            let bottom = corners[0].lerp(corners[1], uv.x);
            let top = corners[3].lerp(corners[2], uv.x);
            bottom.lerp(top, uv.y)
        };
        for (u, v) in [(0.1, 0.2), (0.5, 0.5), (0.9, 0.3), (0.0, 1.0), (0.77, 0.95)] {
            let uv = inverse_bilinear(forward(Vec2::new(u, v)), corners).unwrap();
            assert!(uv.distance(Vec2::new(u, v)) < 1e-3, "{u},{v} -> {uv}");
        }
        assert!(inverse_bilinear(Vec2::new(5.0, 5.0), corners).is_none());
    }

    #[test]
    fn ground_height_follows_ramps_and_steps_at_cliffs() {
        // A 2×2 lattice (one quad): left column level 0, right column level 1.
        let mut g = FloorGrid::lattice(1, 2, 2);
        for id in g.ids().collect::<Vec<_>>() {
            g.point_mut(id).terrain = Terrain::Ground;
        }
        let right = [
            FloorGrid::lattice_id(2, 1, 0),
            FloorGrid::lattice_id(2, 1, 1),
        ];
        for id in right {
            g.point_mut(id).height = 1;
        }
        g.finish();
        let left_x = g.point(FloorGrid::lattice_id(2, 0, 0)).pos.x;
        let right_x = g.point(right[0]).pos.x;
        let at = |t: f32| Vec3::new(left_x + (right_x - left_x) * t, 0.0, 0.0);

        // Cliff: steps in the middle.
        assert_eq!(g.ground_height(at(0.25)), Some(0.0));
        assert_eq!(g.ground_height(at(0.75)), Some(LAYER_HEIGHT));

        // Ramp: slopes smoothly.
        g.point_mut(right[0]).terrain = Terrain::Ramp;
        g.finish();
        let mid = g.ground_height(at(0.5)).unwrap();
        assert!((mid - LAYER_HEIGHT / 2.0).abs() < 1e-3, "{mid}");
        assert_eq!(
            g.ground_height(Vec3::new(500.0, 0.0, 500.0)),
            None,
            "far off the island"
        );
    }

    #[test]
    fn a_ramp_slopes_only_towards_its_partner() {
        // Upper level (1) on the left, lower (0) on the right; the ramp in the middle of the
        // cliff edge leads right, down to the lower level.
        let g = floor(
            &[
                "...", //
                "./.", //
                "...",
            ],
            Some(&["110", "110", "110"]),
        );
        let ramp = FloorGrid::lattice_id(3, 1, 1);
        let right = FloorGrid::lattice_id(3, 2, 1);
        assert_eq!(g.ramp_partner(ramp), Some(right));
        assert_eq!(g.ramp_partner(right), None, "only ramps have partners");
        // The two quads on the right share the ramp's edge to its partner: slopes. The two on
        // the left are flat (all on level 1): not slopes.
        let slopes: Vec<bool> = (0..g.quads.len()).map(|q| g.is_slope_quad(q)).collect();
        let right_quads = (0..g.quads.len())
            .filter(|&q| g.quads[q].contains(&ramp) && g.quads[q].contains(&right))
            .count();
        assert_eq!(right_quads, 2);
        assert_eq!(slopes.iter().filter(|s| **s).count(), 2, "{slopes:?}");

        // A ramp on a corner of its level (the lower level all around it on two sides) still
        // slopes only one way: no tent.
        let corner = floor(
            &[
                "...", //
                "./.", //
                "...",
            ],
            Some(&["110", "110", "000"]),
        );
        let slopes = (0..corner.quads.len())
            .filter(|&q| corner.is_slope_quad(q))
            .count();
        assert!(slopes <= 2, "{slopes} slope quads");
    }

    /// Builds a lattice floor from ASCII art: ` ` void, `#` wall, `.` ground, `/` ramp,
    /// `~` liquid, `=` bridge, `S` secret wall, `D` locked door, `>` stairs, `@` player start, `k` iron key (on ground).
    /// `heights` (same shape, digits) sets height levels; omit it for a flat floor.
    fn floor(rows: &[&str], heights: Option<&[&str]>) -> FloorGrid {
        let columns = rows[0].len() as u32;
        let mut g = FloorGrid::lattice(1, columns, rows.len() as u32);
        for (z, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let id = FloorGrid::lattice_id(columns, x as u32, z as u32);
                let terrain = match c {
                    '.' | '@' | 'k' => Terrain::Ground,
                    '/' => Terrain::Ramp,
                    '#' => Terrain::Wall,
                    '~' => Terrain::Liquid,
                    '=' => Terrain::Bridge,
                    'S' => Terrain::SecretWall,
                    'D' => Terrain::LockedDoor,
                    '>' => Terrain::StairsDown,
                    _ => Terrain::Void,
                };
                g.point_mut(id).terrain = terrain;
                if let Some(heights) = heights {
                    let digit = heights[z].as_bytes()[x];
                    g.point_mut(id).height = digit - b'0';
                }
                match c {
                    '@' => g.spawns.push(Spawn {
                        point: id,
                        kind: SpawnKind::PlayerStart,
                    }),
                    'k' => g.spawns.push(Spawn {
                        point: id,
                        kind: SpawnKind::Key(KeyKind::Iron),
                    }),
                    _ => {}
                }
            }
        }
        g
    }

    /// Point `(x, z)` of a test floor (all test floors are undistorted lattices, so the column
    /// count is the number of points in the first row).
    fn id(g: &FloorGrid, x: u32, z: u32) -> PointId {
        let columns = g
            .points
            .iter()
            .take_while(|p| p.pos.y == g.points[0].pos.y)
            .count() as u32;
        FloorGrid::lattice_id(columns, x, z)
    }

    #[test]
    fn simple_floor_is_valid() {
        let g = floor(&["#####", "#@.>#", "#####"], None);
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn locked_room_with_reachable_key_is_valid() {
        let g = floor(
            &["#######", "#@.k.>#", "###D###", "##...##", "#######"],
            None,
        );
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn key_behind_its_own_door_is_invalid() {
        let g = floor(
            &["#######", "#@...>#", "###D###", "##.k.##", "#######"],
            None,
        );
        assert!(matches!(
            validate_floor(&g, true),
            Err(FloorError::Unreachable(_))
        ));
    }

    #[test]
    fn stairs_behind_secret_wall_are_invalid() {
        let g = floor(&["######", "#@.S>#", "######"], None);
        assert_eq!(validate_floor(&g, true), Err(FloorError::StairsBlocked));
    }

    #[test]
    fn secret_room_is_valid() {
        let g = floor(
            &["#######", "#@..>.#", "###S###", "##...##", "#######"],
            None,
        );
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn rivers_block_and_bridges_cross() {
        let river = floor(&["#####", "#@~>#", "#####"], None);
        assert_eq!(validate_floor(&river, true), Err(FloorError::StairsBlocked));
        let bridge = floor(&["#####", "#@=>#", "#####"], None);
        assert_eq!(validate_floor(&bridge, true), Ok(()));
        // You can see across a river.
        assert!(river.line_of_sight(id(&river, 1, 1), id(&river, 3, 1)));
    }

    #[test]
    fn cliffs_block_and_ramps_connect() {
        let cliff = floor(&[" @..> "], Some(&["000110"]));
        assert_eq!(validate_floor(&cliff, true), Err(FloorError::StairsBlocked));
        let ramp = floor(&[" @./> "], Some(&["000110"]));
        assert_eq!(validate_floor(&ramp, true), Ok(()));
        // Two levels at once is a cliff even with a ramp.
        let too_steep = floor(&[" @./> "], Some(&["000220"]));
        assert_eq!(
            validate_floor(&too_steep, true),
            Err(FloorError::StairsBlocked)
        );
    }

    #[test]
    fn path_goes_around_walls() {
        let g = floor(&["#####", "#@#.#", "#.#.#", "#...#", "#####"], None);
        let path = g.find_path(id(&g, 1, 1), id(&g, 3, 1)).unwrap();
        assert_eq!(*path.last().unwrap(), id(&g, 3, 1));
        assert!(path.iter().all(|p| g.is_walkable(*p)));
        assert!(g.find_path(id(&g, 1, 1), id(&g, 2, 1)).is_none());
    }

    #[test]
    fn diagonals_need_both_sides_free() {
        let open = floor(&["...", "...", "..."], None);
        let diagonal = open
            .steps(id(&open, 0, 0))
            .any(|(to, _)| to == id(&open, 1, 1));
        assert!(diagonal, "open quads allow diagonal moves");
        let walled = floor(&[".#", ".."], None);
        let cut = walled
            .steps(id(&walled, 0, 0))
            .any(|(to, _)| to == id(&walled, 1, 1));
        assert!(!cut, "no cutting past a wall corner");
    }

    #[test]
    fn walls_and_higher_ground_block_sight() {
        let walls = floor(&["#####", "#.#.#", "#...#", "#####"], None);
        assert!(!walls.line_of_sight(id(&walls, 1, 1), id(&walls, 3, 1)));
        assert!(walls.line_of_sight(id(&walls, 1, 2), id(&walls, 3, 2)));

        let hill = floor(&["....."], Some(&["00200"]));
        assert!(!hill.line_of_sight(id(&hill, 0, 0), id(&hill, 4, 0)));
        let from_above = floor(&["....."], Some(&["20200"]));
        assert!(from_above.line_of_sight(id(&from_above, 0, 0), id(&from_above, 4, 0)));
    }

    #[test]
    fn nearest_point_works_on_a_distorted_grid() {
        let mut g = FloorGrid::lattice(1, 4, 4);
        let target = FloorGrid::lattice_id(4, 2, 1);
        let moved = g.point(target).pos + Vec2::new(0.6, -0.4);
        g.point_mut(target).pos = moved;
        g.finish();
        let found = g.nearest_point(Vec3::new(moved.x + 0.1, 3.0, moved.y));
        assert_eq!(found, Some(target));
    }
}
