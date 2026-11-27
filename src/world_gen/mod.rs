//! Seeded floor generation: hub, normal, city and boss floors, zones and barriers, secrets,
//! locked rooms, and where everything spawns.
//!
//! ## What this module produces
//! A `FloorGrid` resource per floor: the points (position, height level, terrain), the quads
//! between them and the spawn requests (`FloorGrid::spawns`). It does *not* build meshes (that's
//! `terrain`) or spawn monsters, plants, chests and NPCs (their modules do that when they see
//! `FloorGenerated`). It only spawns the `Stairs` entity.
//!
//! ## How a floor is generated (`generate_floor`)
//! 1. Read what's needed from the plan and the content registries (`content.rs`).
//! 2. Paint the layout on a `Canvas`, a square raster in world space (`canvas.rs`), by floor
//!    kind: `hub.rs`, `city.rs` (hand-made templates, `stamp.rs`), `normal.rs` and `boss.rs`
//!    (zoned islands, `island.rs`, populated by `spawns.rs`).
//! 3. Build the floor's hex-derived grid (`FloorGrid::hex_quads`, Townscaper-style irregular
//!    quads) and give every grid point the terrain of the canvas cell under it, repairing thin
//!    walls, crossings and doors that sampling would break (`sample.rs`).
//! 4. Check it with `validate_floor`. If it fails (it shouldn't: the tests try thousands of
//!    seeds), try again with fresh random streams, and as a last resort build a tiny plain
//!    floor that always passes.
//!
//! All randomness comes from `RunRng::for_floor(depth, "...")` streams, so the same seed always
//! gives the same floor, whatever the player did before.

pub mod api;
mod boss;
mod canvas;
mod city;
mod content;
mod features;
mod hub;
mod island;
mod noise;
mod normal;
mod sample;
mod spawns;
mod stamp;
mod styles;
mod systems;
#[cfg(test)]
mod tests;

use bevy::prelude::*;

use crate::core::grid::{FloorGenerator, FloorGrid, SpawnKind, Terrain, validate_floor};
use crate::core::rng::RunRng;
use crate::core::states::AppState;
use crate::core::tower::{FloorKind, TowerPlan};

use canvas::Canvas;
pub use content::FloorContent;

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
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(OnExit(AppState::InRun), systems::forget_floor);
    }
}

/// Builds floor `depth` of the run with seed `rng` and tower `plan`. Registered as the
/// `FloorGenerator`. Reads content registries from `world` (read-only).
pub fn generate_floor(world: &World, rng: &RunRng, plan: &TowerPlan, depth: u32) -> FloorGrid {
    let content = FloorContent::read(world, plan, depth);
    for attempt in 0..MAX_ATTEMPTS {
        let grid = build_floor(&content, rng, attempt);
        match validate_floor(&grid, content.needs_stairs()) {
            Ok(()) => return grid,
            Err(error) => {
                warn!("floor {depth} (attempt {attempt}) failed validation: {error:?}; retrying")
            }
        }
    }
    error!("floor {depth}: every attempt failed validation; using a plain fallback floor");
    let canvas = fallback_floor(&content);
    finish_grid(canvas, depth, &mut rng.for_floor(depth, "grid"))
}

/// One generation attempt (not validated). `attempt` picks fresh random streams for the
/// layout and spawns; attempt 0 is what a seed normally produces.
pub fn build_floor(content: &FloorContent, rng: &RunRng, attempt: u32) -> FloorGrid {
    let (canvas, mut grid_rng) = build_canvas(content, rng, attempt);
    finish_grid(canvas, content.depth, &mut grid_rng)
}

/// The layout painted on a canvas, plus the random stream that shapes the floor's grid.
fn build_canvas(
    content: &FloorContent,
    rng: &RunRng,
    attempt: u32,
) -> (Canvas, chacha20::ChaCha8Rng) {
    let canvas = match content.kind {
        FloorKind::Hub => hub::build(content),
        FloorKind::City => city::build(content, rng),
        FloorKind::Normal => normal::build(content, rng, attempt),
        FloorKind::Boss => boss::build(content, rng, attempt),
    };
    let grid_rng = match content.kind {
        FloorKind::Hub => hub::hub_rng(),
        _ => rng.for_floor(content.depth, &stream_label("grid", attempt)),
    };
    (canvas, grid_rng)
}

/// Canvas → hex-derived `FloorGrid` (see `sample.rs`). `rng` shapes the grid.
fn finish_grid(canvas: Canvas, depth: u32, rng: &mut chacha20::ChaCha8Rng) -> FloorGrid {
    sample::canvas_to_grid(&canvas, depth, rng).0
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
fn fallback_floor(content: &FloorContent) -> Canvas {
    const SIZE: u32 = 21;
    let mut canvas = Canvas::new(SIZE, SIZE);
    let centre = canvas.index(SIZE / 2, SIZE / 2);
    for p in 0..canvas.len() {
        if canvas.distance(p, centre) <= 8.5 {
            canvas.set(p, Terrain::Ground, 0);
        }
    }
    canvas.spawn(canvas.index(SIZE / 2, 3), SpawnKind::PlayerStart);
    if content.needs_stairs() {
        let stairs = canvas.index(SIZE / 2, SIZE - 4);
        canvas.terrain[stairs] = Terrain::StairsDown;
    }
    if let Some(boss) = content.boss {
        canvas.spawn(centre, SpawnKind::Monster(boss));
    }
    canvas
}
