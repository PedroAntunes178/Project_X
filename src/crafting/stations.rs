//! Cauldrons and campfires: spawning them on every floor, and opening their window when a
//! player interacts with one.

use bevy::prelude::*;

use super::CraftingStation;
use super::api::{CraftRefusal, CraftRefused};
use super::rules::{STATION_REACH, hostile_within, in_reach};
use super::window::{CraftingWindow, spawn_crafting_window};
use crate::content::stations::station_model;
use crate::core::components::{
    Dead, Faction, FloorPos, Health, Interactable, Model, STATION_HOSTILE_RADIUS, SpawnIndex,
    Station,
};
use crate::core::grid::{FloorGrid, SpawnKind, StationKind};
use crate::core::messages::{FloorGenerated, InteractIntent, Teleported};
use crate::core::states::AppState;

/// The golden angle (radians): turning the n-th station by `n × GOLDEN_ANGLE` makes them face
/// different ways without any randomness (cosmetic randomness must never use `RunRng`).
const GOLDEN_ANGLE: f32 = 2.399_963;

/// Whether this module handles stations of `kind` (rune desks belong to the runes module).
pub fn is_crafting_station(kind: StationKind) -> bool {
    matches!(kind, StationKind::Cauldron | StationKind::Campfire)
}

/// On `FloorGenerated`: remove the old floor's cauldrons and campfires, then spawn one entity
/// per `SpawnKind::Station { kind: Cauldron | Campfire, .. }` of the new floor.
pub fn spawn_stations(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    old: Query<Entity, With<CraftingStation>>,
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
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let SpawnKind::Station { kind, quality } = spawn.kind else {
            continue;
        };
        if !is_crafting_station(kind) {
            continue;
        }
        let station = Station { kind, quality };
        let yaw = (index as f32 * GOLDEN_ANGLE).rem_euclid(std::f32::consts::TAU);
        let entity = commands
            .spawn((
                Name::new(super::rules::station_name(station)),
                CraftingStation,
                station,
                Interactable {
                    radius: STATION_REACH,
                },
                Model(station_model(kind, quality)),
                Transform::from_translation(grid.world_pos(spawn.point))
                    .with_rotation(Quat::from_rotation_y(yaw)),
                FloorPos(spawn.point),
                SpawnIndex(index as u32),
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        teleported.write(Teleported { entity });
    }
}

/// The closest `Interactable` whose radius reaches `actor`, from `(entity, position, radius)`
/// candidates. Used for `InteractIntent { target: None }` ("interact with what's nearest").
pub fn nearest_interactable(
    actor: Vec3,
    candidates: impl IntoIterator<Item = (Entity, Vec3, f32)>,
) -> Option<Entity> {
    candidates
        .into_iter()
        .map(|(entity, position, radius)| (entity, actor.xz().distance(position.xz()), radius))
        .filter(|(_, distance, radius)| distance <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _, _)| entity)
}

/// Positions of every living hostile creature.
pub type HostileQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Faction,
        Option<&'static Health>,
    ),
    Without<Dead>,
>;

/// Whether a living hostile is within `STATION_HOSTILE_RADIUS` of `position`.
pub fn enemies_near(position: Vec3, hostiles: &HostileQuery) -> bool {
    let positions = hostiles
        .iter()
        .filter(|(_, faction, health)| {
            **faction == Faction::Hostile && health.is_none_or(|h| !h.is_dead())
        })
        .map(|(transform, _, _)| transform.translation);
    hostile_within(position, positions, STATION_HOSTILE_RADIUS)
}

/// `InteractIntent` on a cauldron or campfire within reach opens its window, unless a hostile
/// is near (then `CraftRefused { EnemiesNear }`, shown as a short notice).
///
/// Runs in `Update` while the game is running: opening a window is bookkeeping, and once the
/// window is open single-player freezes (`ModalWindow`), so nothing else happens meanwhile.
/// Other modules (foraging, chests, NPCs, rune desks) read the same intents and skip the ones
/// that aren't theirs, as this system does.
#[allow(clippy::too_many_arguments)]
pub fn open_station_windows(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    stations: Query<(&Station, &Interactable, &Transform), With<CraftingStation>>,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    actors: Query<&Transform>,
    hostiles: HostileQuery,
    windows: Query<&CraftingWindow>,
    mut refused: MessageWriter<CraftRefused>,
) {
    for intent in intents.read() {
        let Ok(actor_transform) = actors.get(intent.actor) else {
            continue;
        };
        let actor = actor_transform.translation;
        let target = match intent.target {
            Some(target) => target,
            None => {
                let candidates = interactables
                    .iter()
                    .map(|(entity, t, i)| (entity, t.translation, i.radius));
                match nearest_interactable(actor, candidates) {
                    Some(nearest) => nearest,
                    None => continue,
                }
            }
        };
        let Ok((station, interactable, transform)) = stations.get(target) else {
            continue; // not a cauldron or campfire
        };
        if !in_reach(actor, transform.translation, interactable.radius) {
            debug!("{} is too far away to use {target}", intent.actor);
            continue;
        }
        // One crafting window per player (the second click of a double click, say).
        if windows.iter().any(|w| w.crafter == intent.actor) {
            continue;
        }
        if enemies_near(actor, &hostiles) {
            refused.write(CraftRefused {
                crafter: intent.actor,
                reason: CraftRefusal::EnemiesNear,
            });
            continue;
        }
        spawn_crafting_window(&mut commands, intent.actor, target, *station);
    }
}
