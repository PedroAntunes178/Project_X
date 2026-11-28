//! Buildings on the floor (see `core::structures`): kept ones on the footprints of the hub and
//! cities, abandoned ones in the rooms of normal floors.
//!
//! ## The grid problem
//! A building has straight walls, but the floor's grid (`FloorGrid::hex_quads`) is irregular.
//! We **fit the grid to the walls**: the grid points nearest to each wall line are moved onto
//! it (corners and the doorway first, then every point close to a line, then one end of every
//! grid edge that still crosses a line). Afterwards no grid edge goes straight from inside the
//! building to outside, so the points on the wall lines decide everything:
//!
//! - wall points become `Terrain::BuildingWall` (they block movement and sight, like a wall);
//! - the point in the doorway (and in an abandoned building's gaps) stays walkable ground;
//! - the points inside are walkable ground.
//!
//! Walking, line of sight, the map and the fog of war all read the grid, so they follow the
//! walls exactly. The points only move a little (less than a meter), the grid keeps its
//! topology (point ids stay stable) and every quad must stay convex; if a spot can't be fitted
//! that way, the building tries another turn or spot.
//!
//! The building's pieces (walls, floor tiles, furniture) are drawn by the `terrain` module in
//! the building's own regular frame (`FloorLayout::structures`), not on the grid's quads.

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;
use rand::seq::SliceRandom;

use crate::core::grid::{PointId, Terrain, quad_is_convex};
use crate::core::structures::{MODULE, Side, StructureDef, StructurePlan, WallKind};

use super::api::{PlacedStructure, RoomRole, to_world};
use super::layout::Layout;

/// Points this close to a wall line (meters) are moved onto it.
const SNAP: f32 = 0.8;
/// A corner or the doorway takes the nearest point within this distance (meters).
const ANCHOR_REACH: f32 = 1.3;
/// Points closer than this to a line count as on it.
const ON_LINE: f32 = 0.01;
/// After fitting, no two points may be closer than this (meters).
const MIN_GAP: f32 = 0.6;
/// How much ground (meters) around the walls must be free and flat.
const MARGIN: f32 = 1.0;
/// Chance that a wall or window of an abandoned building has fallen down (a walkable gap).
const BREAK_CHANCE: f64 = 0.3;
/// How many ruins a normal floor tries to get (fewer if they don't fit).
const RUINS_PER_FLOOR: (u32, u32) = (1, 2);

/// A structure and its parsed layout, ready to place.
#[derive(Debug, Clone)]
pub struct Blueprint {
    pub def: StructureDef,
    pub plan: StructurePlan,
}

/// Where to try a building: its centre, its turn (quarter turns) and the level of its floor.
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    pub centre: Vec2,
    pub turns: u32,
    pub level: u8,
}

impl Spot {
    fn angle(self) -> f32 {
        self.turns as f32 * FRAC_PI_2
    }
}

/// Tries to build `blueprint` at `spot`. `free(p)` says whether point `p` may become part of the
/// building (flat ground on the right level, nothing spawned on it...); every point within
/// `MARGIN` of the building must be free. Abandoned buildings break some of their walls with
/// `rng`. On success the grid is changed and the building is added to `layout.structures`;
/// otherwise nothing changes.
pub fn try_build(
    layout: &mut Layout,
    blueprint: &Blueprint,
    spot: Spot,
    free: &impl Fn(&Layout, usize) -> bool,
    rng: &mut ChaCha8Rng,
) -> Option<PlacedStructure> {
    let plan = &blueprint.plan;
    let half = plan.half_extent();
    let angle = spot.angle();
    let local_of = |layout: &Layout, p: usize| {
        let d = layout.pos(p) - spot.centre;
        let turned = Quat::from_rotation_y(-angle) * Vec3::new(d.x, 0.0, d.y);
        Vec2::new(turned.x, turned.z)
    };

    // Points near the building, in its own space.
    let reach = half + Vec2::splat(MARGIN + 2.0 * MODULE);
    let nearby: Vec<(usize, Vec2)> = (0..layout.len())
        .map(|p| (p, local_of(layout, p)))
        .filter(|(_, l)| l.x.abs() <= reach.x && l.y.abs() <= reach.y)
        .collect();
    let within = |l: Vec2, margin: f32| l.x.abs() <= half.x + margin && l.y.abs() <= half.y + margin;
    if nearby
        .iter()
        .any(|&(p, l)| within(l, MARGIN) && !free(layout, p))
    {
        return None;
    }

    // 1. Fit the grid to the walls (in the building's own space).
    let mut local: Vec<Vec2> = nearby.iter().map(|&(_, l)| l).collect();
    let mut on_line = vec![false; nearby.len()];
    let anchor = |target: Vec2, local: &mut [Vec2], on_line: &mut [bool]| {
        let best = (0..local.len())
            .filter(|&i| !on_line[i])
            .min_by(|&a, &b| {
                local[a]
                    .distance(target)
                    .total_cmp(&local[b].distance(target))
            })?;
        (local[best].distance(target) <= ANCHOR_REACH).then(|| {
            local[best] = target;
            on_line[best] = true;
            best
        })
    };
    for corner in plan.corners() {
        anchor(corner, &mut local, &mut on_line)?;
    }
    let door_slot = plan.door();
    let door_index = anchor(
        plan.slot_centre(door_slot.side, door_slot.index),
        &mut local,
        &mut on_line,
    )?;
    for i in 0..local.len() {
        if !on_line[i] && outline_distance(local[i], half) < SNAP {
            local[i] = project(local[i], half);
            on_line[i] = true;
        }
    }
    // Grid edges still crossing a wall line: move the end nearer to the line onto it.
    let index_of = |p: usize| nearby.iter().position(|&(q, _)| q == p);
    for _ in 0..8 {
        let mut changed = false;
        for i in 0..local.len() {
            if on_line[i] || !strictly_inside(local[i], half) {
                continue;
            }
            for n in layout.neighbors(nearby[i].0) {
                let Some(j) = index_of(n) else {
                    continue;
                };
                if on_line[j] || strictly_inside(local[j], half) {
                    continue;
                }
                let k = if outline_distance(local[i], half) <= outline_distance(local[j], half) {
                    i
                } else {
                    j
                };
                local[k] = project(local[k], half);
                on_line[k] = true;
                changed = true;
                if k == i {
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }

    // 2. Check the fitted grid: every quad still clearly convex, no points squeezed together,
    //    no edge left crossing a wall.
    let world: Vec<Vec2> = local
        .iter()
        .map(|&l| to_world(spot.centre, angle, l))
        .collect();
    let mut positions: Vec<Vec2> = (0..layout.len()).map(|p| layout.pos(p)).collect();
    for (i, &(p, _)) in nearby.iter().enumerate() {
        positions[p] = world[i];
    }
    let moved: HashSet<usize> = nearby
        .iter()
        .enumerate()
        .filter(|&(i, &(p, _))| world[i].distance(layout.pos(p)) > 1e-4)
        .map(|(_, &(p, _))| p)
        .collect();
    let quads_ok = layout.grid.quads.iter().all(|quad| {
        !quad.iter().any(|c| moved.contains(&c.index()))
            || quad_is_convex(quad.map(|c| positions[c.index()]))
    });
    if !quads_ok {
        return None;
    }
    for &m in &moved {
        if nearby
            .iter()
            .any(|&(q, _)| q != m && positions[q].distance(positions[m]) < MIN_GAP)
        {
            return None;
        }
    }
    for i in 0..local.len() {
        if !strictly_inside(local[i], half) || on_line[i] {
            continue;
        }
        for n in layout.neighbors(nearby[i].0) {
            if index_of(n).is_none_or(|j| !on_line[j] && !strictly_inside(local[j], half)) {
                return None;
            }
        }
    }
    // Everything that moves or becomes part of the building must be free (the margin check
    // above doesn't reach every point an edge pulled onto a wall line).
    let changed = |i: usize| on_line[i] || strictly_inside(local[i], half);
    if (0..local.len()).any(|i| changed(i) && !free(layout, nearby[i].0))
        || moved.iter().any(|&p| !free(layout, p))
    {
        return None;
    }
    let door_point = nearby[door_index].0;
    let has_inside = layout
        .neighbors(door_point)
        .any(|n| index_of(n).is_some_and(|j| !on_line[j] && strictly_inside(local[j], half)));
    let has_outside = layout.neighbors(door_point).any(|n| {
        index_of(n).is_none_or(|j| !on_line[j] && !strictly_inside(local[j], half))
            && layout.is_walkable(n)
    });
    if !has_inside || !has_outside {
        return None;
    }

    // 3. Which wall slot each point on a line belongs to; abandoned buildings lose some walls.
    let mut walls = plan.walls.clone();
    let slot_of = |l: Vec2| slot_at(plan, l);
    if !blueprint.def.kept {
        // Only walls with a point on them can become gaps you walk through. Walls across a
        // walkway always fall, so the walkway goes on through the ruin.
        let used: HashSet<(Side, u32)> = (0..local.len())
            .filter(|&i| on_line[i])
            .filter_map(|i| slot_of(local[i]))
            .collect();
        let on_walkway: HashSet<(Side, u32)> = (0..local.len())
            .filter(|&i| on_line[i] && layout.walkway[nearby[i].0])
            .filter_map(|i| slot_of(local[i]))
            .collect();
        for wall in &mut walls {
            let breakable = matches!(wall.kind, WallKind::Wall | WallKind::Window);
            let slot = (wall.side, wall.index);
            let broken = on_walkway.contains(&slot)
                || (used.contains(&slot) && rng.random_bool(BREAK_CHANCE));
            if breakable && broken {
                wall.kind = WallKind::Gap;
            }
        }
    }
    let kind_at = |l: Vec2| -> WallKind {
        let Some((side, index)) = slot_of(l) else {
            return WallKind::Wall; // a corner
        };
        let slot = walls
            .iter()
            .find(|w| w.side == side && w.index == index)
            .map_or(WallKind::Wall, |w| w.kind);
        // Only the middle of a doorway or gap is open: near the next wall piece it's wall.
        let centre = plan.slot_centre(side, index);
        let open = l.distance(centre) < MODULE * 0.45;
        match slot {
            WallKind::Door | WallKind::Gap if open => WallKind::Gap,
            WallKind::Door | WallKind::Gap => WallKind::Wall,
            kind => kind,
        }
    };

    // 4. Build it.
    let mut inside = Vec::new();
    let mut outline = Vec::new();
    for (i, &(p, _)) in nearby.iter().enumerate() {
        layout.grid.points[p].pos = world[i];
        if on_line[i] {
            let terrain = if p == door_point || kind_at(local[i]) == WallKind::Gap {
                Terrain::Ground
            } else {
                Terrain::BuildingWall
            };
            layout.set(p, terrain, spot.level);
            layout.walkway[p] = false;
            outline.push(PointId(p as u32));
        } else if strictly_inside(local[i], half) {
            layout.set(p, Terrain::Ground, spot.level);
            inside.push(PointId(p as u32));
        }
    }
    layout.grid.finish();
    let npc_spot = plan.cells.iter().find(|(_, c)| *c == 'N').and_then(|&(cell, _)| {
        let at = to_world(spot.centre, angle, plan.cell_centre(cell));
        inside
            .iter()
            .copied()
            .min_by(|&a, &b| {
                let d = |p: PointId| layout.pos(p.index()).distance(at);
                d(a).total_cmp(&d(b))
            })
    });
    let (inside, furniture) = place_furniture(layout, blueprint, spot, inside, door_point, npc_spot);
    let placed = PlacedStructure {
        id: blueprint.def.id,
        kept: blueprint.def.kept,
        centre: spot.centre,
        level: spot.level,
        angle,
        walls,
        inside,
        outline,
        door: PointId(door_point as u32),
        npc_spot,
        furniture,
    };
    layout.structures.push(placed.clone());
    Some(placed)
}

/// Makes blocking furniture block: while a walkable step inside the building (a grid edge, or
/// a diagonal across a quad) passes through a piece's footprint, the end of that step nearest
/// the piece becomes `Terrain::Furniture`. Players then walk around beds and tables instead of
/// through them. Never the points next to the doorway or the NPC's spot, and never a point whose
/// blocking would cut off part of the room (that step then stays). Returns the inside points
/// left walkable and the furniture points.
fn place_furniture(
    layout: &mut Layout,
    blueprint: &Blueprint,
    spot: Spot,
    mut inside: Vec<PointId>,
    door: usize,
    npc_spot: Option<PointId>,
) -> (Vec<PointId>, Vec<PointId>) {
    /// A piece's footprint plus half a body: steps closer than this to its middle (meters)
    /// would walk through it.
    const CLEARANCE: f32 = 1.0;
    let plan = &blueprint.plan;
    let mut furniture = Vec::new();
    let mut kept_open: HashSet<PointId> = HashSet::new();
    for &(cell, letter) in &plan.cells {
        let blocks = blueprint
            .def
            .furniture
            .iter()
            .any(|f| f.letter == letter && f.blocks);
        if !blocks {
            continue;
        }
        let at = to_world(spot.centre, spot.angle(), plan.furniture_spot(cell).0);
        while let Some(point) = crossing_step(layout, &inside, door, at, CLEARANCE, &kept_open) {
            let protected = Some(point) == npc_spot
                || point.index() == door
                || layout.neighbors(point.index()).any(|n| n == door);
            if protected {
                kept_open.insert(point);
                continue;
            }
            layout.set_terrain(point.index(), Terrain::Furniture);
            let reached = layout.flood(door, |i| layout.is_walkable(i));
            if inside.iter().all(|&p| p == point || reached[p.index()]) {
                inside.retain(|&p| p != point);
                furniture.push(point);
            } else {
                layout.set_terrain(point.index(), Terrain::Ground);
                kept_open.insert(point);
            }
        }
    }
    (inside, furniture)
}

/// The end nearest `at` of some walkable step inside the building (between inside points or
/// the doorway) that passes within `clearance` of `at`, skipping ends in `kept_open`.
fn crossing_step(
    layout: &Layout,
    inside: &[PointId],
    door: usize,
    at: Vec2,
    clearance: f32,
    kept_open: &HashSet<PointId>,
) -> Option<PointId> {
    let room: HashSet<usize> = inside.iter().map(|p| p.index()).chain([door]).collect();
    let in_room = |p: usize| room.contains(&p) && layout.is_walkable(p);
    let mut steps: Vec<(usize, usize)> = Vec::new();
    for &a in &room {
        for b in layout.neighbors(a) {
            if a < b && in_room(a) && in_room(b) {
                steps.push((a, b));
            }
        }
    }
    for quad in &layout.grid.quads {
        let c = quad.map(|p| p.index());
        if c.iter().all(|&p| in_room(p)) {
            steps.push((c[0], c[2]));
            steps.push((c[1], c[3]));
        }
    }
    steps
        .into_iter()
        .filter(|&(a, b)| distance_to_segment(at, layout.pos(a), layout.pos(b)) < clearance)
        .flat_map(|(a, b)| [a, b])
        .map(|p| PointId(p as u32))
        .filter(|p| !kept_open.contains(p))
        .min_by(|&a, &b| {
            let d = |p: PointId| layout.pos(p.index()).distance(at);
            d(a).total_cmp(&d(b)).then(a.cmp(&b))
        })
}

/// Distance from `p` to the segment `a`–`b`.
fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 {
        ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

/// Like `try_build`, but undoes the building if afterwards something can't be reached from
/// `start` any more: the inside of any building, the points in `must_reach`, or (if `must_reach` is
/// `None`) any walkable point at all (a wall cut a walkway).
pub fn try_build_connected(
    layout: &mut Layout,
    blueprint: &Blueprint,
    spot: Spot,
    start: usize,
    must_reach: Option<&[usize]>,
    free: &impl Fn(&Layout, usize) -> bool,
    rng: &mut ChaCha8Rng,
) -> Option<PlacedStructure> {
    let backup = layout.grid.points.clone();
    let walkway = layout.walkway.clone();
    let placed = try_build(layout, blueprint, spot, free, rng)?;
    let reachable = layout.reachable_with_secrets(start);
    // The inside of every building so far (this one included) must stay reachable.
    let inside_ok = layout
        .structures
        .iter()
        .flat_map(|s| &s.inside)
        .all(|p| reachable[p.index()]);
    let rest_ok = match must_reach {
        Some(points) => points.iter().all(|&p| reachable[p]),
        None => (0..layout.len()).all(|p| reachable[p] || !layout.is_walkable(p)),
    };
    if inside_ok && rest_ok {
        return Some(placed);
    }
    layout.grid.points = backup;
    layout.walkway = walkway;
    layout.grid.finish();
    layout.structures.pop();
    None
}

/// Abandoned buildings in the rooms of a normal floor (`RUINS_PER_FLOOR`), never in the start
/// or stairs room or a locked or secret room. Call when the stairs are placed and before
/// anything else spawns: monsters and chests may then end up inside. `start` must stay
/// connected to everything.
pub fn build_ruins(layout: &mut Layout, blueprints: &[Blueprint], start: usize, rng: &mut ChaCha8Rng) {
    if blueprints.is_empty() {
        return;
    }
    let wanted = rng.random_range(RUINS_PER_FLOOR.0..=RUINS_PER_FLOOR.1);
    let mut rooms: Vec<usize> = (0..layout.rooms.len())
        .filter(|&r| {
            let room = &layout.rooms[r];
            !room.is_sealed()
                && !matches!(room.role, RoomRole::Start | RoomRole::Stairs)
                && !room.points.contains(&start)
        })
        .collect();
    rooms.shuffle(rng);
    let start_pos = layout.pos(start);
    let mut built = 0;
    for r in rooms {
        if built >= wanted {
            break;
        }
        let level = layout.rooms[r].level;
        let centre = layout.pos(layout.rooms[r].centre);
        let free = |l: &Layout, p: usize| {
            matches!(l.terrain(p), Terrain::Ground | Terrain::Wall)
                && l.height(p) == level
                && !l.reserved[p]
                && !l.outline[p]
                && !l.has_spawn(p)
                && !in_structure(l, p)
        };
        let mut order: Vec<usize> = (0..blueprints.len()).collect();
        order.shuffle(rng);
        let nudges = nudges(rng);
        'search: for b in order {
            for &nudge in &nudges {
                for turns in turns_facing(&blueprints[b].plan, start_pos - centre) {
                    let spot = Spot {
                        centre: centre + nudge,
                        turns,
                        level,
                    };
                    if let Some(placed) =
                        try_build_connected(layout, &blueprints[b], spot, start, None, &free, rng)
                    {
                        // The building belongs to the room (spawns and the stairs go by room).
                        let points = placed.inside.iter().chain(&placed.outline);
                        for p in points.map(|p| p.index()) {
                            if layout.room_of[p] != Some(r) {
                                layout.room_of[p] = Some(r);
                                layout.rooms[r].points.push(p);
                            }
                        }
                        built += 1;
                        break 'search;
                    }
                }
            }
        }
    }
}

/// Is point `p` part of a building already placed?
pub fn in_structure(layout: &Layout, p: usize) -> bool {
    let id = PointId(p as u32);
    layout
        .structures
        .iter()
        .any(|s| s.inside.contains(&id) || s.outline.contains(&id))
}

/// The turns to try, best first: the doorway facing `towards` (a direction in the world) first.
pub fn turns_facing(plan: &StructurePlan, towards: Vec2) -> Vec<u32> {
    let door = plan.door().side.outward();
    let mut turns: Vec<u32> = (0..4).collect();
    let facing = |t: u32| {
        let out = to_world(Vec2::ZERO, t as f32 * FRAC_PI_2, door);
        -out.dot(towards.normalize_or_zero())
    };
    turns.sort_by(|&a, &b| facing(a).total_cmp(&facing(b)));
    turns
}

/// Small shifts of a building's centre to try when a spot doesn't fit (meters): none first,
/// then up to a meter each way, nearer ones first.
pub fn nudges(rng: &mut ChaCha8Rng) -> Vec<Vec2> {
    const STEPS: [f32; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];
    let mut nudges: Vec<Vec2> = STEPS
        .iter()
        .flat_map(|&x| STEPS.map(|z| Vec2::new(x, z)))
        .collect();
    nudges.shuffle(rng);
    nudges.sort_by(|a, b| a.length().total_cmp(&b.length()));
    nudges
}

/// Distance from `l` (building space) to the nearest wall line.
fn outline_distance(l: Vec2, half: Vec2) -> f32 {
    l.distance(project(l, half))
}

/// The nearest point on the outline (the rectangle's edge) to `l`.
fn project(l: Vec2, half: Vec2) -> Vec2 {
    if strictly_inside(l, half) {
        let to_x = half.x - l.x.abs();
        let to_z = half.y - l.y.abs();
        if to_x < to_z {
            Vec2::new(half.x * l.x.signum(), l.y)
        } else {
            Vec2::new(l.x, half.y * l.y.signum())
        }
    } else {
        l.clamp(-half, half)
    }
}

fn strictly_inside(l: Vec2, half: Vec2) -> bool {
    l.x.abs() < half.x - ON_LINE && l.y.abs() < half.y - ON_LINE
}

/// The wall slot under a point on the outline (`None` at a corner).
fn slot_at(plan: &StructurePlan, l: Vec2) -> Option<(Side, u32)> {
    let half = plan.half_extent();
    let at_x = (l.x.abs() - half.x).abs() < ON_LINE * 2.0;
    let at_z = (l.y.abs() - half.y).abs() < ON_LINE * 2.0;
    let index = |along: f32, length: u32| {
        ((along / MODULE).floor().max(0.0) as u32).min(length.saturating_sub(1))
    };
    match (at_x, at_z) {
        (true, true) => None,
        (false, true) => {
            let side = if l.y < 0.0 { Side::North } else { Side::South };
            Some((side, index(l.x + half.x, plan.size.x)))
        }
        (true, false) => {
            let side = if l.x < 0.0 { Side::West } else { Side::East };
            Some((side, index(l.y + half.y, plan.size.y)))
        }
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::FloorGrid;
    use crate::core::structures::{StructureLook, StructurePlaces, StructureRole};
    use crate::core::ids::{ModelId, StructureId};
    use rand::SeedableRng;

    const LOOK: StructureLook = StructureLook {
        piece_width: 4.0,
        scale: 0.6,
        wall: ModelId("w"),
        wall_variants: &[],
        window: ModelId("w"),
        doorway: ModelId("w"),
        corner: ModelId("w"),
        floor: ModelId("w"),
        rubble: None,
    };

    pub fn blueprint(layout: &'static str, kept: bool) -> Blueprint {
        Blueprint {
            def: StructureDef {
                id: StructureId("test"),
                name: "Test",
                layout,
                kept,
                role: StructureRole::House,
                places: StructurePlaces {
                    hub: true,
                    city: true,
                    normal: true,
                    biomes: &[],
                    depths: (0, 99),
                },
                look: LOOK,
                furniture: &[],
            },
            plan: StructurePlan::parse(layout).unwrap(),
        }
    }

    const HOUSE: &str = "
        +####+
        #....#
        #....D
        #....#
        +####+
    ";

    /// A flat round island of ground on a hex grid.
    fn island(seed: u64) -> Layout {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let grid = FloorGrid::hex_quads(1, FloorGrid::hex_rings_for_radius(14.0), &mut rng);
        let mut layout = Layout::new(grid, 0);
        for p in 0..layout.len() {
            if layout.pos(p).length() < 14.0 {
                layout.set(p, Terrain::Ground, 0);
            }
        }
        layout
    }

    fn ground(layout: &Layout, p: usize) -> bool {
        layout.terrain(p) == Terrain::Ground
    }

    /// Tries spots around the middle until one fits.
    fn build_somewhere(layout: &mut Layout, kept: bool, seed: u64) -> Option<PlacedStructure> {
        let blueprint = blueprint(HOUSE, kept);
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        for nudge in nudges(&mut rng) {
            for turns in 0..4 {
                let spot = Spot {
                    centre: nudge,
                    turns,
                    level: 0,
                };
                if let Some(p) = try_build(layout, &blueprint, spot, &ground, &mut rng) {
                    return Some(p);
                }
            }
        }
        None
    }

    #[test]
    fn buildings_fit_most_grids_and_keep_them_sound() {
        let mut fitted = 0;
        for seed in 0..40 {
            let mut layout = island(seed);
            let Some(placed) = build_somewhere(&mut layout, true, seed) else {
                continue;
            };
            fitted += 1;
            let grid = &layout.grid;
            for quad in &grid.quads {
                assert!(quad_is_convex(quad.map(|c| grid.point(c).pos)));
            }
            // Inside is reached only through the doorway.
            let door = placed.door;
            assert!(grid.is_walkable(door));
            let outside = grid.nearest_point(Vec3::new(0.0, 0.0, 12.0)).unwrap();
            let without_door = grid.flood_fill(outside, |id| id != door && grid.is_walkable(id));
            for p in &placed.inside {
                assert!(!without_door.contains(p), "seed {seed}: inside reached past the walls");
            }
            let with_door = grid.flood_fill(outside, |id| grid.is_walkable(id));
            for p in &placed.inside {
                assert!(with_door.contains(p), "seed {seed}: inside not reachable");
            }
        }
        assert!(fitted >= 36, "only {fitted} of 40 grids fitted a building");
    }

    #[test]
    fn walls_block_sight_between_inside_and_outside() {
        let mut leaks = 0;
        let mut pairs = 0;
        for seed in 0..10 {
            let mut layout = island(seed);
            let Some(placed) = build_somewhere(&mut layout, true, seed) else {
                continue;
            };
            let grid = &layout.grid;
            let door_pos = grid.point(placed.door).pos;
            let outside: Vec<PointId> = grid
                .ids()
                .filter(|&id| {
                    let l = placed.to_local(grid.point(id).pos);
                    grid.is_walkable(id)
                        && l.x.abs() > 6.0
                        && l.y.abs() > 5.0
                        && grid.point(id).pos.distance(door_pos) > 3.0
                })
                .collect();
            for &a in &placed.inside {
                for &b in &outside {
                    // Sight through the doorway is fine: only count lines that cross a wall.
                    let (pa, pb) = (grid.point(a).pos, grid.point(b).pos);
                    let to_door = (door_pos - pa).normalize();
                    if (pb - pa).normalize().dot(to_door) > 0.8 {
                        continue;
                    }
                    pairs += 1;
                    if grid.line_of_sight(a, b) {
                        leaks += 1;
                    }
                }
            }
        }
        assert!(pairs > 100);
        assert!(
            // Line of sight samples the nearest grid point every half meter, so a line can slip
        // between two wall points now and then (about 2%).
        leaks * 33 < pairs,
            "{leaks} of {pairs} lines of sight leak through walls"
        );
    }

    #[test]
    fn abandoned_buildings_break_some_walls() {
        let mut gaps = 0;
        for seed in 0..10 {
            let mut layout = island(seed);
            if let Some(placed) = build_somewhere(&mut layout, false, seed) {
                gaps += placed.walls.iter().filter(|w| w.kind == WallKind::Gap).count();
            }
        }
        assert!(gaps > 0);
    }
}
