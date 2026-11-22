//! Normal floors: a floating island split into zones, with terraces, crossings, secrets,
//! monsters and loot. The heavy lifting is in `island.rs` and `spawns.rs`; this file decides
//! the island's size, asks the biome's style for its shape (`styles.rs`) and puts the steps in
//! order.

use bevy::prelude::*;
use rand::RngExt;

use crate::core::biomes::Barrier;
use crate::core::difficulty::floor_size;
use crate::core::rng::RunRng;

use super::canvas::Canvas;
use super::content::FloorContent;
use super::features::{furnish, shaping};
use super::island::{Island, IslandSpec, ZoneKind};
use super::spawns::{Populate, place_stairs, place_start, populate};
use super::stream_label;
use super::styles::outline;

pub fn build(content: &FloorContent, run_rng: &RunRng, attempt: u32) -> Canvas {
    let depth = content.depth;
    let rules = &content.rules;
    let mut rng = run_rng.for_floor(depth, &stream_label("layout", attempt));
    let size = floor_size(depth);
    let canvas = Canvas::new(size, size);

    // Outline in the biome's style, around a turned ellipse (sometimes round, sometimes long).
    let half = size as f32 / 2.0 - 1.5;
    let radii = Vec2::new(
        half * rng.random_range(0.8..1.0),
        half * rng.random_range(0.65..1.0),
    );
    let centre = Vec2::splat((size - 1) as f32 / 2.0);
    let angle = rng.random_range(0.0..std::f32::consts::PI);
    let shape = outline(content.style, &canvas, centre, radii, angle, &[], &mut rng);
    let land_points: Vec<usize> = (0..shape.land.len()).filter(|&p| shape.land[p]).collect();
    let root_seed = land_points[rng.random_range(0..land_points.len())];

    let shaping = shaping(content, &mut rng);
    let cliff = content.barrier == Barrier::Cliff;
    let spec = IslandSpec {
        land: shape.land,
        zone_count: rng.random_range(rules.zones.0..=rules.zones.1.max(rules.zones.0)) as usize,
        barrier: content.barrier,
        root_seed,
        root_points: Vec::new(),
        root_height: if cliff {
            rng.random_range(0..=2)
        } else {
            rng.random_range(0..=shaping.max_height.min(1))
        },
        locked_rooms: usize::from(rng.random::<f32>() < rules.locked_zone_chance),
        secret_rooms: usize::from(rng.random::<f32>() < rules.secret_zone_chance),
        shaping,
    };
    let mut island = Island::build(size, size, spec, &mut rng);

    // The player starts in the root zone; the stairs wait in the zone farthest along the
    // crossings (ties: the farthest away).
    let start = place_start(&mut island, 0, &mut rng);
    furnish(&mut island, content, &shape.rock, start, &mut rng);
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
