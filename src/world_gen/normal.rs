//! Normal floors: noise-shaped islands in the biome's separator, with rooms on them, joined by
//! bridges and fords and connected by walkways.
//!
//! The steps, in order (each in its own file):
//! 1. a hex-derived grid big enough for the floor (`FloorGrid::hex_quads`);
//! 2. land, separator and terraced heights from one noise value per point, then chasms,
//!    rivers and ponds if the biome has them (`land.rs`);
//! 3. rooms, each flattened to one level, and which is the start, locked or secret
//!    (`rooms.rs`);
//! 4. bridges and fords between the islands (`crossings.rs`);
//! 5. walkways between the rooms, doors of locked and secret rooms (`walkways.rs`);
//! 6. the player start, then walls, rock and obstacles (`features.rs`), then reconnecting
//!    anything they cut off (`walkways.rs`);
//! 7. the remaining room roles and the stairs (`spawns.rs`), abandoned buildings in some rooms
//!    (`structures.rs`), and everything that spawns (`spawns.rs`).

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::difficulty::floor_size;
use crate::core::grid::{FloorGrid, POINT_SPACING};
use crate::core::rng::RunRng;

use super::api::RoomRole;
use super::content::FloorContent;
use super::crossings::join_islands;
use super::features::build_walls;
use super::land::{NoiseSeed, settle_liquids, shape_land};
use super::layout::Layout;
use super::rooms::{add_room, assign_early_roles, assign_late_roles, place_rooms};
use super::spawns::{Populate, place_stairs, place_start, populate};
use super::stream_label;
use super::structures::build_ruins;
use super::walkways::{connect_leftovers, connect_rooms, widen};

pub fn build(content: &FloorContent, run_rng: &RunRng, attempt: u32) -> Layout {
    let depth = content.depth;
    let rules = &content.rules;
    let mut rng = run_rng.for_floor(depth, &stream_label("layout", attempt));
    let mut grid_rng = run_rng.for_floor(depth, &stream_label("grid", attempt));
    let radius = floor_radius(depth);
    let grid = FloorGrid::hex_quads(
        depth,
        FloorGrid::hex_rings_for_radius(radius),
        &mut grid_rng,
    );
    let levels = rng.random_range(rules.height_levels.0..=rules.height_levels.1);
    let mut layout = Layout::new(grid, levels);
    let seed = NoiseSeed::draw(&mut rng);
    let keep_out = vec![false; layout.len()];

    let shape = shape_land(&mut layout, rules, radius, &keep_out, seed);
    let wanted = room_count(rules, radius, &mut rng);
    place_rooms(&mut layout, rules, wanted, radius, &keep_out, &mut rng);
    ensure_a_room(&mut layout);
    let start_room = assign_early_roles(&mut layout, rules, None, &mut rng);
    join_islands(&mut layout, &shape, rules.land_threshold, radius, &mut rng);
    // Rooms may have changed the banks of a lake.
    settle_liquids(&mut layout);

    connect_rooms(&mut layout, rules, &mut rng);
    widen(
        &mut layout,
        rng.random_range(rules.walkway_width.0..=rules.walkway_width.1),
    );
    let start = place_start(&mut layout, start_room, &mut rng);
    build_walls(&mut layout, rules, seed, &mut rng);
    connect_leftovers(&mut layout, start, None);
    assign_late_roles(&mut layout, start, &mut rng);
    let stairs_room = layout.room_with(RoomRole::Stairs);
    place_stairs(&mut layout, stairs_room, start, &mut rng);
    layout.prune_unreachable();
    let mut ruin_rng = run_rng.for_floor(depth, &stream_label("structures", attempt));
    build_ruins(&mut layout, &content.structures, start, &mut ruin_rng);

    let mut spawn_rng = run_rng.for_floor(depth, &stream_label("spawns", attempt));
    let mut field_rng = run_rng.for_floor(depth, "field_stations");
    populate(
        &mut layout,
        content,
        start,
        Populate {
            mini_boss: true,
            field_stations: true,
        },
        &mut spawn_rng,
        &mut field_rng,
    );
    layout
}

/// How far from the centre a floor's land may reach, in meters (from `difficulty::floor_size`).
pub fn floor_radius(depth: u32) -> f32 {
    floor_size(depth) as f32 * POINT_SPACING / 2.0 - POINT_SPACING
}

/// How many rooms to place: the biome's range is for the first floor's size; bigger floors get
/// proportionally more (same number of rooms per area).
pub fn room_count(rules: &LayoutRules, radius: f32, rng: &mut ChaCha8Rng) -> usize {
    let wanted = rng.random_range(rules.rooms.0..=rules.rooms.1) as f32;
    let area = (radius / floor_radius(1)).powi(2);
    (wanted * area).round().max(1.0) as usize
}

/// If no room fit anywhere (it shouldn't happen), one small room in the middle of the floor.
pub fn ensure_a_room(layout: &mut Layout) {
    if !layout.rooms.is_empty() {
        return;
    }
    let centre = layout.nearest(Vec2::ZERO);
    let points: Vec<usize> = (0..layout.len())
        .filter(|&p| layout.distance(p, centre) <= 3.0 * POINT_SPACING && !layout.outline[p])
        .collect();
    add_room(layout, RoomRole::Plain, centre, points);
}
