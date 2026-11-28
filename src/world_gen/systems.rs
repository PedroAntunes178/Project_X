//! The ECS side: when to change floors, and what happens when we do.
//!
//! Floor changes are requested three ways:
//! - entering `AppState::InRun` builds the run's current floor (`RunState::depth`);
//! - `DescendRequested` (the stairs) goes one floor down;
//! - `TravelRequested { depth }` goes to any floor (Returning Feather, resuming a save...).
//!
//! Requests are collected into the `PendingFloor` resource by a normal system, then an
//! *exclusive* system (`build_pending_floor`, which takes `&mut World`) does the work. It needs
//! the whole `World` because the floor generator reads content registries straight from it.

use bevy::prelude::*;

use crate::content::biomes::{OMINOUS_STAIRS, STAIRS_DOWN};
use crate::core::components::{FloorPos, Interactable, Model};
use crate::core::grid::{FloorGenerator, FloorGrid, Terrain};
use crate::core::memory::FloorMemory;
use crate::core::messages::FloorGenerated;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::core::tower::FloorKind;
use crate::world_gen::api::{DescendRequested, FloorLayout, Stairs, TravelRequested};

use super::{generate, generate_floor};

/// How close (world units) a player must walk to the stairs to use them.
const STAIRS_RADIUS: f32 = 2.0;

/// A floor change waiting to happen.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PendingFloor {
    #[default]
    None,
    /// Whatever `RunState::depth` says (used when a run starts or resumes).
    Current,
    Depth(u32),
}

/// `OnEnter(AppState::InRun)`: build the run's current floor.
pub fn request_current_floor(mut pending: ResMut<PendingFloor>) {
    *pending = PendingFloor::Current;
}

/// Turns stairs and travel messages into a `PendingFloor`. If several arrive in one frame,
/// travel wins over descending (it names an exact floor).
pub fn read_floor_requests(
    mut descend: MessageReader<DescendRequested>,
    mut travel: MessageReader<TravelRequested>,
    run: Option<Res<RunState>>,
    mut pending: ResMut<PendingFloor>,
) {
    let Some(run) = run else {
        // Nothing to descend from yet: drop the messages.
        descend.clear();
        travel.clear();
        return;
    };
    let last = run.plan.total_floors;
    for _ in descend.read() {
        let from = match *pending {
            PendingFloor::Depth(depth) => depth,
            _ => run.depth,
        };
        *pending = PendingFloor::Depth((from + 1).min(last));
    }
    if let Some(request) = travel.read().last() {
        *pending = PendingFloor::Depth(request.depth.min(last));
    }
}

/// Does the floor change: despawns the old floor's stairs, updates `RunState`, generates the
/// new floor, applies what the player already discovered there (`FloorMemory`), inserts the
/// `FloorGrid` and `FloorLayout` resources, spawns the stairs and sends `FloorGenerated`.
///
/// An *exclusive system*: it takes `&mut World` instead of queries and resources, so it can
/// hand the whole world to the floor generator. Exclusive systems run alone (nothing in
/// parallel), which is fine for something that happens once per floor.
pub fn build_pending_floor(world: &mut World) {
    let pending = *world.resource::<PendingFloor>();
    let (Some(run), Some(&rng)) = (
        world.get_resource::<RunState>(),
        world.get_resource::<RunRng>(),
    ) else {
        return; // the run doesn't exist yet (keep the request for later)
    };
    let depth = match pending {
        PendingFloor::None => return,
        PendingFloor::Current => run.depth,
        PendingFloor::Depth(depth) => depth,
    };
    *world.resource_mut::<PendingFloor>() = PendingFloor::None;

    // 1. The old floor goes away. (Other modules clean up their own entities when they see
    //    `FloorGenerated`.)
    let old_stairs: Vec<Entity> = world
        .query_filtered::<Entity, With<Stairs>>()
        .iter(world)
        .collect();
    for entity in old_stairs {
        world.despawn(entity);
    }

    // 2. Where we are now.
    let plan = {
        let mut run = world.resource_mut::<RunState>();
        run.depth = depth;
        if run
            .plan
            .floor(depth)
            .is_some_and(|f| f.kind == FloorKind::City)
        {
            run.last_city = Some(run.last_city.map_or(depth, |c| c.max(depth)));
        }
        run.plan.clone()
    };

    // 3. Generate (with the registered generator, so tests and demos can swap it). Our own
    //    generator also tells us the floor's rooms and walkways.
    let ours = generate_floor as crate::core::grid::FloorGeneratorFn;
    let generator = world.get_resource::<FloorGenerator>().map_or(ours, |g| g.0);
    let (mut grid, layout) = if std::ptr::fn_addr_eq(generator, ours) {
        generate(world, &rng, &plan, depth)
    } else {
        (generator(world, &rng, &plan, depth), FloorLayout::default())
    };

    // 4. Doors opened and secrets found on an earlier visit stay open.
    if let Some(memory) = world.resource::<RunState>().memory(depth) {
        apply_memory(&mut grid, memory);
    }

    // 5. Stairs. Stairs down to a boss floor look ominous.
    let next_is_boss = plan
        .floor(depth + 1)
        .is_some_and(|f| f.kind == FloorKind::Boss);
    let model = if next_is_boss {
        OMINOUS_STAIRS
    } else {
        STAIRS_DOWN
    };
    let stairs: Vec<_> = grid
        .points_with(Terrain::StairsDown)
        .map(|p| (p, grid.world_pos(p)))
        .collect();
    for (point, position) in stairs {
        world.spawn((
            Name::new("Stairs down"),
            Stairs,
            Interactable {
                radius: STAIRS_RADIUS,
            },
            FloorPos(point),
            Model(model),
            Transform::from_translation(position),
            DespawnOnExit(AppState::InRun),
        ));
    }

    info!(
        "Floor {depth}: {:?}, {} points, {} spawns",
        plan.floor(depth).map(|f| f.kind),
        grid.len(),
        grid.spawns.len()
    );
    world.insert_resource(grid);
    world.insert_resource(layout);
    world.write_message(FloorGenerated { depth });
}

/// Locked doors the player opened stand open (`OpenDoor`); secret walls they found become plain
/// ground.
pub fn apply_memory(grid: &mut FloorGrid, memory: &FloorMemory) {
    for &point in &memory.opened_points {
        if point.index() >= grid.len() {
            continue;
        }
        let opened = match grid.terrain(point) {
            Terrain::LockedDoor => Terrain::OpenDoor,
            Terrain::SecretWall => Terrain::Ground,
            _ => continue,
        };
        grid.point_mut(point).terrain = opened;
    }
}

/// `OnExit(AppState::InRun)`: the floor belongs to the run.
pub fn forget_floor(mut commands: Commands, mut pending: ResMut<PendingFloor>) {
    commands.remove_resource::<FloorGrid>();
    commands.remove_resource::<FloorLayout>();
    *pending = PendingFloor::None;
}
