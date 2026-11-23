//! Spawning plants: one entity per `SpawnKind::Gatherable` on every new floor.

use bevy::prelude::*;
use rand::RngExt;

use super::ForagingPlant;
use super::gather::{GatherRoll, PLANT_REACH};
use crate::core::biomes::GatherableDef;
use crate::core::components::{FloorPos, Gatherable, Interactable, Model, SpawnIndex};
use crate::core::grid::{FloorGrid, SpawnKind};
use crate::core::messages::{FloorGenerated, Teleported};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};

/// How many items one plant gives before the Foraging bonus.
/// (`GatherableDef` has no amount yet; see the proposed core changes in the task report.)
pub const BASE_AMOUNT: u32 = 1;

/// The golden angle (radians). Turning the n-th plant by `n × GOLDEN_ANGLE` makes neighbouring
/// plants face clearly different ways, without any randomness (see `plant_yaw`).
const GOLDEN_ANGLE: f32 = 2.399_963;

/// Which way the plant of spawn `index` faces (a rotation around Y).
///
/// This is purely cosmetic. Cosmetic randomness must never use `RunRng` (it could change the
/// tower), so instead of a random angle we derive one from the spawn index: same floor, same
/// look, and no RNG involved at all.
pub fn plant_yaw(index: u32) -> f32 {
    (index as f32 * GOLDEN_ANGLE).rem_euclid(std::f32::consts::TAU)
}

/// On `FloorGenerated`: remove the old floor's plants, then spawn every `SpawnKind::Gatherable`
/// of the new floor that hasn't been gathered yet.
///
/// Each plant also gets its yield roll (`GatherRoll`) here, from the floor's own `RunRng`
/// stream. Rolling for *every* gatherable spawn in index order (even the gathered ones) means
/// each plant always has the same roll for a given seed, whatever order you pick them in and
/// however often you come back.
#[allow(clippy::too_many_arguments)]
pub fn spawn_plants(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    run_rng: Option<Res<RunRng>>,
    gatherables: Res<Registry<GatherableDef>>,
    old: Query<Entity, With<ForagingPlant>>,
    mut teleported: MessageWriter<Teleported>,
) {
    // Several floors in one frame (unlikely): only the last one matters.
    let Some(floor) = floors.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(grid) = grid else {
        warn!("FloorGenerated for depth {} but no FloorGrid", floor.depth);
        return;
    };
    let depth = floor.depth;
    let seed = run_rng.as_deref().copied().unwrap_or(RunRng::new(0));
    let mut rng = seed.for_floor(depth, "foraging");
    let memory = run.as_deref().and_then(|r| r.memory(depth));

    let mut count = 0;
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let SpawnKind::Gatherable(item) = spawn.kind else {
            continue;
        };
        let index = index as u32;
        // Roll first, so skipping a spawn never shifts the rolls of the ones after it.
        let roll: f32 = rng.random();
        if memory.is_some_and(|m| m.used_spawns.contains(&index)) {
            continue; // gathered on an earlier visit
        }
        let Some(def) = gatherables.get(item) else {
            warn!("floor {depth}: no GatherableDef for {item}");
            continue;
        };
        let position = grid.world_pos(spawn.point);
        let entity = commands
            .spawn((
                Name::new(format!("Plant ({item})")),
                ForagingPlant { depth },
                Gatherable {
                    item,
                    amount: BASE_AMOUNT,
                },
                Interactable {
                    radius: PLANT_REACH,
                },
                GatherRoll(roll),
                Model(def.model),
                Transform::from_translation(position)
                    .with_rotation(Quat::from_rotation_y(plant_yaw(index))),
                FloorPos(spawn.point),
                SpawnIndex(index),
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        // It just appeared somewhere: anything smoothing its position should snap.
        teleported.write(Teleported { entity });
        count += 1;
    }
    debug!("floor {depth}: {count} plants");
}
