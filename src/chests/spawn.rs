//! Spawning a floor's chests, keys and padlocks on `FloorGenerated`.
//!
//! - `SpawnKind::Chest` → a [`Chest`] (closed, or [`Emptied`] if opened on an earlier visit).
//! - `SpawnKind::Key(kind)` → the key lying on the ground as [`Loot`] (unless already taken).
//!   Iron Keys are bound to their floor.
//! - every `Terrain::LockedDoor` point → a [`Padlock`] to click. Doors opened earlier are already
//!   `Terrain::OpenDoor` (`world_gen` applies `FloorMemory::opened_points`), so they get none.

use std::collections::HashSet;

use bevy::prelude::*;

use super::ChestsFloorEntity;
use super::keys::{found_key_instance, key_item};
use crate::chests::api::{Chest, Emptied, Loot, LootTableId, Padlock, ground_marker};
use crate::content::loot::{
    CHEST_EMPTIED_MODEL, CHEST_MODEL, CHEST_TABLE, GOLD_CHEST_EMPTIED_MODEL, GOLD_CHEST_MODEL,
    GOLD_CHEST_TABLE, HIDDEN_ROOM_TABLE, PADLOCK_MODEL,
};
use crate::core::components::{FloorPos, Interactable, Model, SpawnIndex};
use crate::core::grid::{FloorGrid, PointId, SpawnKind, Terrain};
use crate::core::items::ItemDef;
use crate::core::messages::{FloorGenerated, Teleported};
use crate::core::motion::facing_rotation;
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};
use crate::terrain::api::door_angle;

/// How close (meters) the player walks to a chest before opening it.
pub const CHEST_REACH: f32 = 1.5;
/// How close to a key or a loot item before picking it up.
pub const LOOT_REACH: f32 = 1.0;
/// How close to a padlock before trying a key. The door point itself can't be walked on, so the
/// player stops on the point next to it (see `player::api::REACH_SLACK`).
pub const PADLOCK_REACH: f32 = 1.5;
/// Height of a padlock above the door's ground (meters).
pub const PADLOCK_HEIGHT: f32 = 0.9;

/// The points reachable from the player start without going through a locked door or a secret
/// wall, *as the floor was generated*: doors opened since (`FloorMemory::opened_points`, now
/// `OpenDoor`) and secret walls found since (now `Ground`) still count as closed. Chests outside
/// this area are in locked or secret rooms.
///
/// `None` if the floor has no player start (then every chest counts as out in the open).
pub fn open_area(grid: &FloorGrid, opened: &HashSet<PointId>) -> Option<HashSet<PointId>> {
    let start = grid
        .spawns
        .iter()
        .find(|spawn| spawn.kind == SpawnKind::PlayerStart)?
        .point;
    Some(grid.flood_fill(start, |id| grid.is_walkable(id) && !opened.contains(&id)))
}

/// Which loot table a chest uses: Gold-Key chests are the richest, then chests in locked or
/// secret rooms, then the ones out in the open.
pub fn chest_table(locked: bool, in_open_area: bool) -> LootTableId {
    match (locked, in_open_area) {
        (true, _) => GOLD_CHEST_TABLE,
        (false, false) => HIDDEN_ROOM_TABLE,
        (false, true) => CHEST_TABLE,
    }
}

/// Which way a chest at `point` faces: towards the open side (the average direction of the
/// points you can walk to from it), so chests against a wall face into the room.
/// Purely cosmetic and derived from the layout, so no randomness is involved.
pub fn chest_rotation(grid: &FloorGrid, point: PointId) -> Quat {
    let here = grid.world_pos(point);
    let open_side: Vec3 = grid
        .steps(point)
        .map(|(next, _)| (grid.world_pos(next) - here).normalize_or_zero())
        .sum();
    facing_rotation(open_side).unwrap_or(Quat::IDENTITY)
}

/// On `FloorGenerated`: remove the old floor's chests, keys, padlocks and loot, then spawn the
/// new floor's.
#[allow(clippy::too_many_arguments)]
pub fn spawn_floor(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    items: Res<Registry<ItemDef>>,
    old: Query<Entity, With<ChestsFloorEntity>>,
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
    let memory = run.as_deref().and_then(|r| r.memory(depth));
    let used = |index: u32| memory.is_some_and(|m| m.used_spawns.contains(&index));
    let no_opened_points = HashSet::new();
    let open = open_area(
        &grid,
        memory.map_or(&no_opened_points, |m| &m.opened_points),
    );

    let mut spawned = Vec::new();
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let index = index as u32;
        let position = grid.world_pos(spawn.point);
        let common = (
            FloorPos(spawn.point),
            SpawnIndex(index),
            ChestsFloorEntity,
            DespawnOnExit(AppState::InRun),
        );
        match spawn.kind {
            SpawnKind::Chest { locked } => {
                let in_open = open.as_ref().is_none_or(|area| area.contains(&spawn.point));
                let chest = Chest {
                    locked,
                    table: chest_table(locked, in_open),
                    depth,
                };
                let transform = Transform::from_translation(position)
                    .with_rotation(chest_rotation(&grid, spawn.point));
                let name = Name::new(if locked { "Gold-Key chest" } else { "Chest" });
                let entity = if used(index) {
                    let model = if locked {
                        GOLD_CHEST_EMPTIED_MODEL
                    } else {
                        CHEST_EMPTIED_MODEL
                    };
                    commands
                        .spawn((name, chest, Emptied, Model(model), transform, common))
                        .id()
                } else {
                    let model = if locked {
                        GOLD_CHEST_MODEL
                    } else {
                        CHEST_MODEL
                    };
                    commands
                        .spawn((
                            name,
                            chest,
                            Interactable {
                                radius: CHEST_REACH,
                            },
                            Model(model),
                            transform,
                            common,
                        ))
                        .id()
                };
                spawned.push(entity);
            }
            SpawnKind::Key(kind) if !used(index) => {
                let Some(item) = key_item(&items, kind) else {
                    warn!("floor {depth}: no item registered for {kind:?} keys");
                    continue;
                };
                let Some(def) = items.get(item) else {
                    continue;
                };
                let entity = commands
                    .spawn((
                        Name::new(def.name),
                        Loot::Item {
                            item,
                            amount: 1,
                            instance: found_key_instance(kind, item, depth),
                        },
                        Interactable { radius: LOOT_REACH },
                        Model(def.model),
                        Transform::from_translation(position),
                        common,
                        // Keys on the ground look like loot too (see `looks`).
                        children![ground_marker()],
                    ))
                    .id();
                spawned.push(entity);
            }
            _ => {}
        }
    }

    let doors: Vec<PointId> = grid.points_with(Terrain::LockedDoor).collect();
    for point in doors {
        let entity = commands
            .spawn((
                Name::new("Padlock"),
                Padlock { point },
                Interactable {
                    radius: PADLOCK_REACH,
                },
                Model(PADLOCK_MODEL),
                // Turned like the door, so a lock hangs on each of its faces.
                Transform::from_translation(grid.world_pos(point) + Vec3::Y * PADLOCK_HEIGHT)
                    .with_rotation(Quat::from_rotation_y(door_angle(&grid, point))),
                FloorPos(point),
                ChestsFloorEntity,
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        spawned.push(entity);
    }

    // They just appeared: anything smoothing their position should snap.
    for &entity in &spawned {
        teleported.write(Teleported { entity });
    }
    debug!("floor {depth}: {} chests, keys and padlocks", spawned.len());
}
