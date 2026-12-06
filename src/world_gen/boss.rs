//! Boss floors: the boss's hand-made arena, stamped at the far end of the floor, and a
//! procedural approach (noise islands, rooms, bridges, fords and walkways, as on normal floors)
//! leading from the player start to it.
//!
//! Layout (looking down, the arena "south"):
//!
//! ```text
//!   [start]  . . . rooms and walkways . . .   <- the start room is the one farthest away
//!         . . . . [room] . . . .
//!                   =                         <- a bridge or ford crosses the separator to it
//!               [ E E E ]                     <- the arena, turned so its entrances face the
//!               [  ...B ]                        approach
//! ```
//!
//! The arena is an island of its own and a sealed room: bridges, fords and walkways may end at
//! its entrances but never cross it.

use bevy::prelude::*;
use rand::RngExt;

use crate::core::grid::{FloorGrid, POINT_SPACING, SpawnKind, Terrain};
use crate::core::rng::RunRng;

use super::api::RoomRole;
use super::content::FloorContent;
use super::crossings::join_islands;
use super::features::build_walls;
use super::land::{NoiseSeed, settle_liquids, shape_land};
use super::layout::{Layout, Room};
use super::normal::{ensure_a_room, floor_radius, room_count};
use super::rooms::{assign_early_roles, assign_late_roles, place_rooms};
use super::spawns::{Populate, place_start, populate};
use super::stamp::{Mark, Stamp};
use super::stream_label;
use super::structures::build_ruins;
use super::walkways::{connect_leftovers, connect_rooms, widen};

/// Separator kept free of land around the arena, in meters (a bridge or ford crosses it).
const ARENA_GAP: f32 = 2.0 * POINT_SPACING;
/// Room for the approach in front of the arena, in meters.
const APPROACH: f32 = 34.0;
/// The approach is smaller than a whole floor: this share of a normal floor's rooms.
const APPROACH_ROOMS: f32 = 0.6;

pub fn build(content: &FloorContent, run_rng: &RunRng, attempt: u32) -> Layout {
    let depth = content.depth;
    let rules = &content.rules;
    let mut rng = run_rng.for_floor(depth, &stream_label("layout", attempt));
    let mut grid_rng = run_rng.for_floor(depth, &stream_label("grid", attempt));
    let arena = face_north(content.arena.clone().unwrap_or_else(Stamp::round_arena));
    let extent = arena.extent();

    let radius = floor_radius(depth)
        .max(extent.y + APPROACH)
        .max(extent.x / 2.0 + ARENA_GAP + APPROACH / 2.0);
    let grid = FloorGrid::hex_quads(
        depth,
        FloorGrid::hex_rings_for_radius(radius),
        &mut grid_rng,
    );
    let levels = rng.random_range(rules.height_levels.0..=rules.height_levels.1);
    let arena_top = arena.cells.iter().map(|&(_, h)| h).max().unwrap_or(0);
    let mut layout = Layout::new(grid, levels.max(arena_top));

    // The arena at the far (+z) end, as far out as the floor's circle allows: its corners stay
    // inside `radius`. Its entrances (row 0) face the centre.
    let half_width = extent.x / 2.0 + POINT_SPACING;
    let far_row = (radius * radius - half_width * half_width).max(0.0).sqrt() - POINT_SPACING;
    let origin = Vec2::new(-extent.x / 2.0, far_row - extent.y);
    let stamped = arena.paint_on(&mut layout, origin, 0);
    for &p in &stamped.points {
        layout.reserved[p] = true;
    }
    // No approach land beside or behind the arena: it stands alone at the end of the floor.
    let keep_out: Vec<bool> = (0..layout.len())
        .map(|i| layout.pos(i).y >= origin.y - ARENA_GAP)
        .collect();

    // The approach's land and rooms, then the arena as a sealed room entered at its entrances.
    // The template's empty cells are the separator too.
    let seed = NoiseSeed::draw(&mut rng);
    let shape = shape_land(&mut layout, rules, radius, &keep_out, seed);
    for &p in &stamped.points {
        if layout.terrain(p) == Terrain::Void && !layout.outline[p] {
            layout.set_separator(p);
        }
    }
    let wanted = (room_count(rules, radius, &mut rng) as f32 * APPROACH_ROOMS).ceil() as usize;
    place_rooms(
        &mut layout,
        rules,
        wanted.max(1),
        radius,
        &keep_out,
        &mut rng,
    );
    ensure_a_room(&mut layout);

    let arena_points: Vec<usize> = stamped
        .points
        .iter()
        .copied()
        .filter(|&p| layout.is_land(p))
        .collect();
    let boss_at = stamped.marked(Mark::Boss).next();
    let entrances: Vec<usize> = stamped.marked(Mark::Entrance).collect();
    let centre = boss_at.unwrap_or(arena_points[0]);
    let arena_room = layout.rooms.len();
    for &p in &arena_points {
        layout.room_of[p] = Some(arena_room);
    }
    layout.rooms.push(Room {
        role: RoomRole::Arena,
        centre,
        level: entrances.first().map_or(0, |&e| layout.height(e)),
        anchors: if entrances.is_empty() {
            vec![centre]
        } else {
            entrances.clone()
        },
        points: arena_points.clone(),
        door: None,
        links: 0,
    });

    let arena_pos = layout.pos(centre);
    let start_room = assign_early_roles(&mut layout, rules, Some(arena_pos), &mut rng);
    join_islands(&mut layout, &shape, rules.land_threshold, radius, &mut rng);
    settle_liquids(&mut layout);
    connect_rooms(&mut layout, rules, &mut rng);
    widen(
        &mut layout,
        rng.random_range(rules.walkway_width.0..=rules.walkway_width.1),
    );
    let start = place_start(&mut layout, start_room, &mut rng);
    build_walls(&mut layout, rules, seed, &mut rng);
    connect_leftovers(&mut layout, start, Some(&stamped.prefer));

    // Stairs (except on the final floor) wait behind the boss: the arena ground farthest from
    // the entrances.
    if !content.is_final {
        let open = layout.reachable_openly(start);
        let from_entrances = |p: usize| {
            entrances
                .iter()
                .map(|&e| layout.distance(p, e))
                .fold(f32::MAX, f32::min)
        };
        let stairs = arena_points
            .iter()
            .copied()
            .filter(|&p| {
                open[p]
                    && layout.terrain(p) == Terrain::Ground
                    && Some(p) != boss_at
                    && layout
                        .neighbors(p)
                        .all(|q| layout.is_walkable(q) && layout.height(q) == layout.height(p))
            })
            .max_by(|&a, &b| from_entrances(a).total_cmp(&from_entrances(b)));
        if let Some(stairs) = stairs {
            let height = layout.height(stairs);
            layout.set(stairs, Terrain::StairsDown, height);
        }
    }
    assign_late_roles(&mut layout, start, &mut rng);
    layout.prune_unreachable();

    // The boss on its mark, then the approach's monsters and loot.
    if let (Some(boss), Some(at)) = (content.boss, boss_at)
        && layout.is_walkable(at)
    {
        layout.spawn(at, SpawnKind::Monster(boss));
    }
    // Abandoned buildings on the approach (never in the arena: it is sealed).
    let mut ruin_rng = run_rng.for_floor(depth, &stream_label("structures", attempt));
    build_ruins(&mut layout, &content.structures, start, &mut ruin_rng);
    let mut spawn_rng = run_rng.for_floor(depth, &stream_label("spawns", attempt));
    let mut field_rng = run_rng.for_floor(depth, "field_stations");
    populate(
        &mut layout,
        content,
        start,
        Populate {
            mini_boss: false,
            field_stations: false,
        },
        &mut spawn_rng,
        &mut field_rng,
    );
    layout
}

/// Turns the arena so that most of its entrances are on its first row (facing the approach).
fn face_north(arena: Stamp) -> Stamp {
    let (w, h) = (arena.width, arena.rows);
    let count = |on_edge: &dyn Fn(UVec2) -> bool| {
        arena.marked(Mark::Entrance).filter(|&e| on_edge(e)).count()
    };
    // Quarter turns (clockwise) that bring each edge to the top: top, left, bottom, right.
    let edges = [
        (count(&|e| e.y == 0), 0),
        (count(&|e| e.x == 0), 1),
        (count(&|e| e.y + 1 == h), 2),
        (count(&|e| e.x + 1 == w), 3),
    ];
    let turns = edges
        .iter()
        .max_by_key(|(n, turns)| (*n, std::cmp::Reverse(*turns)))
        .map_or(0, |(_, turns)| *turns);
    arena.transformed(turns, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arenas_are_turned_to_face_the_approach() {
        let arena = Stamp::round_arena();
        for turns in 0..4 {
            let facing = face_north(arena.transformed(turns, false));
            assert!(
                facing.marked(Mark::Entrance).all(|e| e.y == 0),
                "turns {turns}"
            );
        }
    }
}
