//! Normal floors: a floating island split into zones, with terraces, crossings, secrets,
//! monsters and loot. The heavy lifting is in `island.rs` and `spawns.rs`; this file decides
//! the island's size and shape and puts the steps in order.

use bevy::prelude::*;
use rand::RngExt;

use crate::core::biomes::Barrier;
use crate::core::difficulty::floor_size;
use crate::core::rng::RunRng;

use super::canvas::Canvas;
use super::content::FloorContent;
use super::island::{Island, IslandSpec, ZoneKind, island_outline};
use super::spawns::{Populate, place_stairs, place_start, populate};
use super::stream_label;

/// Chance of a locked room (with its Iron Key) and of a secret room on a normal floor.
const LOCKED_ROOM_CHANCE: f32 = 0.45;
const SECRET_ROOM_CHANCE: f32 = 0.45;

pub fn build(content: &FloorContent, run_rng: &RunRng, attempt: u32) -> Canvas {
    let depth = content.depth;
    let mut rng = run_rng.for_floor(depth, &stream_label("layout", attempt));
    let size = floor_size(depth);
    let canvas = Canvas::new(size, size);

    // Outline: a turned ellipse, sometimes round, sometimes long.
    let half = size as f32 / 2.0 - 1.5;
    let radii = Vec2::new(
        half * rng.random_range(0.8..1.0),
        half * rng.random_range(0.65..1.0),
    );
    let centre = Vec2::splat((size - 1) as f32 / 2.0);
    let angle = rng.random_range(0.0..std::f32::consts::PI);
    let land = island_outline(&canvas, centre, radii, angle, rng.random(), &[]);
    let land_points: Vec<usize> = (0..land.len()).filter(|&p| land[p]).collect();
    let root_seed = land_points[rng.random_range(0..land_points.len())];

    // Bigger floors have room for more zones.
    let max_zones = (3 + size / 16).min(6) as usize;
    let cliff = content.barrier == Barrier::Cliff;
    let spec = IslandSpec {
        land,
        zone_count: rng.random_range(3..=max_zones),
        barrier: content.barrier,
        root_seed,
        root_points: Vec::new(),
        root_height: if cliff {
            rng.random_range(0..=2)
        } else {
            rng.random_range(0..=1)
        },
        locked_rooms: usize::from(rng.random::<f32>() < LOCKED_ROOM_CHANCE),
        secret_rooms: usize::from(rng.random::<f32>() < SECRET_ROOM_CHANCE),
    };
    let mut island = Island::build(size, size, spec, &mut rng);

    // The player starts in the root zone; the stairs wait in the zone farthest along the
    // crossings (ties: the farthest away).
    let start = place_start(&mut island, 0, &mut rng);
    island.raise_plateaus(start, &mut rng);
    island.scatter_pillars(&mut rng);
    let deepest = (0..island.zones.len())
        .filter(|&z| island.zones[z].kind == ZoneKind::Main && island.zones[z].connected)
        .filter(|&z| z != 0 || island.zones.len() == 1)
        .max_by_key(|&z| island.zones[z].tree_depth);
    let stairs_zones: Vec<usize> = match deepest {
        Some(d) => (0..island.zones.len())
            .filter(|&z| {
                island.zones[z].kind == ZoneKind::Main
                    && island.zones[z].connected
                    && island.zones[z].tree_depth == island.zones[d].tree_depth
            })
            .collect(),
        None => vec![0],
    };
    place_stairs(&mut island, &stairs_zones, start, &mut rng);
    island.settle_liquids();
    island.canvas.prune_unreachable();

    let mut spawn_rng = run_rng.for_floor(depth, &stream_label("spawns", attempt));
    let mut field_rng = run_rng.for_floor(depth, "field_stations");
    populate(
        &mut island,
        content,
        start,
        Populate {
            monsters: true,
            mini_boss: true,
            field_stations: true,
        },
        &mut spawn_rng,
        &mut field_rng,
    );
    island.canvas
}
