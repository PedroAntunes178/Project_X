//! Boss floors: the boss's hand-made arena, stamped at the far end of the floor, and a
//! procedural approach (zones, as on normal floors) leading from the player start to it.
//!
//! Layout (looking down, the arena "south"):
//!
//! ```text
//!   . . . approach zones . . .      <- the player starts in the zone farthest from the arena
//!   . . . . [ plaza ] . . . . .     <- root zone: always flat ground in front of the entrances
//!            = = =                  <- bridges over a two-point gap of abyss
//!          [ E E E ]                <- the arena, turned so its entrances face the approach
//!          [  ...B ]
//! ```

use bevy::prelude::*;
use rand::RngExt;

use crate::core::biomes::Barrier;
use crate::core::difficulty::floor_size;
use crate::core::grid::{SpawnKind, Terrain};
use crate::core::rng::RunRng;

use super::canvas::Canvas;
use super::content::FloorContent;
use super::features::{furnish, shaping};
use super::island::{Island, IslandSpec, ZoneKind};
use super::spawns::{Populate, place_start, populate};
use super::stamp::{Mark, Stamp};
use super::stream_label;
use super::styles::outline;

/// Rows of abyss between the approach and the arena (crossed by bridges).
const GAP_ROWS: u32 = 2;
/// The plaza in front of the arena: rows deep, and points wider than the entrances on each side.
const PLAZA_ROWS: u32 = 3;
const PLAZA_MARGIN: u32 = 3;

pub fn build(content: &FloorContent, run_rng: &RunRng, attempt: u32) -> Canvas {
    let depth = content.depth;
    let mut rng = run_rng.for_floor(depth, &stream_label("layout", attempt));
    let arena = face_north(content.arena.clone().unwrap_or_else(Stamp::round_arena));

    // Room for the arena at the south end plus an approach of at least ~20 rows.
    let size = floor_size(depth).max(arena.width + 10).max(arena.rows + 24);
    let canvas = Canvas::new(size, size);
    let arena_x = (size - arena.width) / 2;
    let arena_z = size - 2 - arena.rows;

    // Entrances, in canvas coordinates.
    let entrances: Vec<UVec2> = arena
        .marked(Mark::Entrance)
        .map(|e| UVec2::new(arena_x + e.x, arena_z + e.y))
        .collect();
    let entrance_height = entrances
        .first()
        .map_or(0, |e| arena.get(e.x - arena_x, e.y - arena_z).1);
    let min_x = entrances.iter().map(|e| e.x).min().unwrap_or(size / 2);
    let max_x = entrances.iter().map(|e| e.x).max().unwrap_or(size / 2);

    // The plaza: flat ground right in front of the entrances (rows above the gap).
    let last_row = arena_z - GAP_ROWS - 1;
    let plaza: Vec<usize> = (last_row + 1 - PLAZA_ROWS..=last_row)
        .flat_map(|z| {
            let from = min_x.saturating_sub(PLAZA_MARGIN).max(1);
            let to = (max_x + PLAZA_MARGIN).min(size - 2);
            (from..=to).map(move |x| (x, z))
        })
        .map(|(x, z)| canvas.index(x, z))
        .collect();

    // The approach's outline fills the rows above the plaza.
    let half_width = size as f32 / 2.0 - 1.5;
    let half_height = (last_row as f32 - 1.0) / 2.0;
    let centre = Vec2::new((size - 1) as f32 / 2.0, 1.0 + half_height);
    let radii = Vec2::new(
        half_width * rng.random_range(0.85..1.0),
        half_height * rng.random_range(0.95..1.15),
    );
    let mut shape = outline(content.style, &canvas, centre, radii, 0.0, &plaza, &mut rng);
    for p in 0..canvas.len() {
        if canvas.xz(p).1 > last_row {
            shape.land[p] = false;
            shape.rock[p] = false;
        }
    }

    // The plaza is the root zone. In cliff biomes, keep the arena level with the plaza.
    let shaping = shaping(content, &mut rng);
    let cliff = content.barrier == Barrier::Cliff;
    let root_height = entrance_height.max(if cliff {
        rng.random_range(0..=2)
    } else {
        rng.random_range(0..=shaping.max_height.min(1))
    });
    // The approach is smaller than a whole floor: at most 5 zones.
    let rules = &content.rules;
    let (min_zones, max_zones) = (rules.zones.0.min(4), rules.zones.1.clamp(1, 5));
    let spec = IslandSpec {
        land: shape.land,
        zone_count: rng.random_range(min_zones..=max_zones.max(min_zones)) as usize,
        barrier: content.barrier,
        root_seed: plaza[plaza.len() / 2],
        root_points: plaza.clone(),
        root_height,
        locked_rooms: usize::from(rng.random::<f32>() < rules.locked_zone_chance),
        secret_rooms: usize::from(rng.random::<f32>() < rules.secret_zone_chance),
        shaping,
    };
    let mut island = Island::build(size, size, spec, &mut rng);

    // Stamp the arena, lifted so its entrances are level with the plaza. Arena points belong
    // to no zone and are reserved, so plateaus, pillars and spawns leave them alone.
    let lift = root_height - entrance_height;
    let arena_points = arena.paint(&mut island.canvas, arena_x, arena_z, lift);
    for &p in &arena_points {
        island.reserved[p] = true;
    }
    // Bridges from each entrance straight across the gap to the plaza.
    for e in &entrances {
        let entrance = island.canvas.index(e.x, e.y);
        if island.canvas.height[entrance] != root_height {
            continue; // an entrance on another level: reached from inside the arena only
        }
        for row in 1..=GAP_ROWS {
            let p = island.canvas.index(e.x, e.y - row);
            island.canvas.set(p, Terrain::Bridge, root_height);
            island.crossing[p] = true;
            island.reserved[p] = true;
        }
    }

    // The player starts as far from the arena as the crossings go.
    let start_zone = (0..island.zones.len())
        .filter(|&z| island.zones[z].kind == ZoneKind::Main && island.zones[z].connected)
        .max_by_key(|&z| {
            let far = island
                .canvas
                .distance(island.zones[z].seed, island.zones[0].seed);
            (island.zones[z].tree_depth, far as u32)
        })
        .unwrap_or(0);
    let start = place_start(&mut island, start_zone, &mut rng);
    furnish(&mut island, content, &shape.rock, start, &mut rng);
    island.settle_liquids();

    // Stairs (except on the final floor) wait behind the boss: the arena ground farthest
    // from the entrances.
    let boss_at = arena
        .marked(Mark::Boss)
        .next()
        .map(|b| island.canvas.index(arena_x + b.x, arena_z + b.y));
    if !content.is_final {
        let open = island.canvas.reachable_openly(start);
        let entrance_points: Vec<usize> = entrances
            .iter()
            .map(|e| island.canvas.index(e.x, e.y))
            .collect();
        let c = &island.canvas;
        let distance_to_entrances = |p: usize| {
            entrance_points
                .iter()
                .map(|&e| c.distance(p, e))
                .fold(f32::MAX, f32::min)
        };
        let stairs = arena_points
            .iter()
            .copied()
            .filter(|&p| {
                open[p]
                    && c.terrain[p] == Terrain::Ground
                    && Some(p) != boss_at
                    && c.neighbors(p)
                        .all(|q| c.is_walkable(q) && c.height[q] == c.height[p])
            })
            .max_by(|&a, &b| distance_to_entrances(a).total_cmp(&distance_to_entrances(b)));
        if let Some(stairs) = stairs {
            island.canvas.terrain[stairs] = Terrain::StairsDown;
        }
    }
    island.canvas.prune_unreachable();

    // The boss on its mark, then the approach's monsters and loot.
    if let (Some(boss), Some(at)) = (content.boss, boss_at)
        && island.canvas.is_walkable(at)
    {
        island.canvas.spawn(at, SpawnKind::Monster(boss));
    }
    let mut spawn_rng = run_rng.for_floor(depth, &stream_label("spawns", attempt));
    let mut field_rng = run_rng.for_floor(depth, "field_stations");
    populate(
        &mut island,
        content,
        start,
        Populate {
            monsters: true,
            mini_boss: false,
            field_stations: false,
        },
        &mut spawn_rng,
        &mut field_rng,
    );
    island.canvas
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
