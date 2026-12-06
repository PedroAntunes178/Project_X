//! Seeded floor generation: hub, normal, city and boss floors, rooms and walkways, secrets,
//! locked rooms, and where everything spawns.
//!
//! ## What this module produces
//! A `FloorGrid` resource per floor: the points (position, height level, terrain), the quads
//! between them and the spawn requests (`FloorGrid::spawns`), plus a `FloorLayout` resource
//! (rooms, walkways, building footprints) for whoever wants to know how the floor was planned.
//! It does *not* build meshes (that's `terrain`) or spawn monsters, plants, chests and NPCs
//! (their modules do that when they see `FloorGenerated`). It only spawns the `Stairs` entity.
//!
//! ## How a floor is generated (`generate_floor`)
//! 1. Read what's needed from the plan and the content registries (`content.rs`).
//! 2. Build the floor's grid (`FloorGrid::hex_quads`, Townscaper-style irregular quads) and
//!    lay the floor out *directly on its point graph* (`layout.rs`), by floor kind:
//!    - `normal.rs`: noise-shaped islands (`land.rs`), rooms (`rooms.rs`), walkways found by
//!      pathfinding (`walkways.rs`, `search.rs`), walls and rock (`features.rs`), spawns
//!      (`spawns.rs`);
//!    - `boss.rs`: the same, leading to the boss's hand-made arena (`stamp.rs`);
//!    - `hub.rs`, `city.rs`: hand-made templates painted onto the grid (`town.rs`).
//! 3. Check it with `validate_floor`. If it fails (it shouldn't: the tests try thousands of
//!    seeds), try again with fresh random streams, and as a last resort build a tiny plain
//!    floor that always passes.
//!
//! All randomness comes from `RunRng::for_floor(depth, "...")` streams, so the same seed always
//! gives the same floor, whatever the player did before.

pub mod api;
mod boss;
mod city;
mod content;
mod crossings;
mod features;
mod hub;
mod land;
mod layout;
mod noise;
mod normal;
mod rooms;
mod search;
mod spawns;
mod stamp;
mod structures;
mod systems;
#[cfg(test)]
mod tests;
mod town;
mod walkways;

use bevy::prelude::*;

use crate::core::grid::{
    FloorGenerator, FloorGrid, POINT_SPACING, SpawnKind, Terrain, validate_floor,
};
use crate::core::rng::RunRng;
use crate::core::states::AppState;
use crate::core::tower::{FloorKind, TowerPlan};

use api::{FloorLayout, RoomRole};
pub use content::FloorContent;
use layout::Layout;

/// How many times a floor is regenerated (with new random streams) if it fails validation.
const MAX_ATTEMPTS: u32 = 4;

pub struct WorldGenPlugin;

impl Plugin for WorldGenPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // `core` uses this to check every floor of a new seed before the run starts.
        app.insert_resource(FloorGenerator(generate_floor))
            .init_resource::<systems::PendingFloor>()
            .add_systems(
                OnEnter(AppState::InRun),
                (systems::request_current_floor, systems::build_pending_floor).chain(),
            )
            .add_systems(
                Update,
                (systems::read_floor_requests, systems::build_pending_floor)
                    .chain()
                    .in_set(api::FloorBuildSystems)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(OnExit(AppState::InRun), systems::forget_floor);
    }
}

/// Builds floor `depth` of the run with seed `rng` and tower `plan`. Registered as the
/// `FloorGenerator`. Reads content registries from `world` (read-only).
pub fn generate_floor(world: &World, rng: &RunRng, plan: &TowerPlan, depth: u32) -> FloorGrid {
    generate(world, rng, plan, depth).0
}

/// `generate_floor`, plus how the floor was planned (rooms, walkways, footprints).
pub fn generate(
    world: &World,
    rng: &RunRng,
    plan: &TowerPlan,
    depth: u32,
) -> (FloorGrid, FloorLayout) {
    let content = FloorContent::read(world, plan, depth);
    for attempt in 0..MAX_ATTEMPTS {
        let (grid, layout) = build_layout(&content, rng, attempt).finish();
        match validate_floor(&grid, content.needs_stairs()) {
            Ok(()) => return (grid, layout),
            Err(error) => {
                warn!("floor {depth} (attempt {attempt}) failed validation: {error:?}; retrying")
            }
        }
    }
    error!("floor {depth}: every attempt failed validation; using a plain fallback floor");
    fallback_floor(&content, rng).finish()
}

/// One generation attempt (not validated). `attempt` picks fresh random streams for the
/// layout and spawns; attempt 0 is what a seed normally produces.
pub fn build_floor(content: &FloorContent, rng: &RunRng, attempt: u32) -> FloorGrid {
    build_layout(content, rng, attempt).finish().0
}

/// One generation attempt, still as a `Layout` (rooms and walkways known).
fn build_layout(content: &FloorContent, rng: &RunRng, attempt: u32) -> Layout {
    match content.kind {
        FloorKind::Hub => hub::build(content),
        FloorKind::City => city::build(content, rng),
        FloorKind::Normal => normal::build(content, rng, attempt),
        FloorKind::Boss => boss::build(content, rng, attempt),
    }
}

/// The name of a random stream for a generation attempt: `"layout"`, `"layout#1"`...
fn stream_label(name: &str, attempt: u32) -> String {
    if attempt == 0 {
        name.to_string()
    } else {
        format!("{name}#{attempt}")
    }
}

/// A plain round island that always passes validation: start, stairs (unless it's the final
/// floor) and the boss, if any. Only used if every real attempt fails.
fn fallback_floor(content: &FloorContent, rng: &RunRng) -> Layout {
    const RADIUS: f32 = 8.0 * POINT_SPACING;
    let mut grid_rng = rng.for_floor(content.depth, "fallback");
    let grid = FloorGrid::hex_quads(
        content.depth,
        FloorGrid::hex_rings_for_radius(RADIUS),
        &mut grid_rng,
    );
    let mut layout = Layout::new(grid, 0);
    let points: Vec<usize> = (0..layout.len())
        .filter(|&p| layout.pos(p).length() <= RADIUS && !layout.outline[p])
        .collect();
    let centre = layout.nearest(Vec2::ZERO);
    rooms::add_room(&mut layout, RoomRole::Plain, centre, points);
    layout.spawn(
        layout.nearest(Vec2::new(0.0, -RADIUS * 0.7)),
        SpawnKind::PlayerStart,
    );
    if content.needs_stairs() {
        let stairs = layout.nearest(Vec2::new(0.0, RADIUS * 0.7));
        layout.set_terrain(stairs, Terrain::StairsDown);
    }
    if let Some(boss) = content.boss {
        layout.spawn(centre, SpawnKind::Monster(boss));
    }
    layout
}
