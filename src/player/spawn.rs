//! Spawning the player when a floor is ready, and moving existing players to the start of each
//! new floor.

use bevy::prelude::*;

use super::health::BaseMaxHealth;
use super::input::{PendingInteraction, ThrowMode};
use super::movement::{WalkPath, nearest_walkable};
use super::training::AgilityTraining;
use crate::content::characters::WANDERER;
use crate::core::components::{
    Dead, Faction, FloorPos, Health, Level, MoveSpeed, Player, Race, Velocity,
};
use crate::core::difficulty::revived_health;
use crate::core::grid::{FloorGrid, PointId, SpawnKind};
use crate::core::items::{Equipment, Gold, Inventory};
use crate::core::messages::{FloorGenerated, Teleported};
use crate::core::monsters::CharacterDef;
use crate::core::party::{ControlledBy, Party, PlayerSlot, PlaysCharacter};
use crate::core::races::RaceDef;
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::states::{AppState, RunState};
use crate::core::stats::Stats;
use crate::core::status::StatusEffects;

/// Where players start on `grid`: the `PlayerStart` spawn, or any walkable point if the floor
/// has none (it always should; `validate_floor` checks it).
pub fn player_start(grid: &FloorGrid) -> Option<PointId> {
    grid.spawns
        .iter()
        .find(|spawn| spawn.kind == SpawnKind::PlayerStart)
        .map(|spawn| spawn.point)
        .filter(|point| point.index() < grid.len())
        .or_else(|| nearest_walkable(grid, Vec3::ZERO))
}

/// Points for `count` players: the start first, then walkable points next to it, so co-op
/// players don't stand inside each other. Falls back to the start when there's no room.
pub fn start_points(grid: &FloorGrid, start: PointId, count: usize) -> Vec<PointId> {
    let around = grid.steps(start).map(|(point, _)| point);
    let mut points: Vec<PointId> = std::iter::once(start).chain(around).take(count).collect();
    points.resize(count, start);
    points
}

/// On `FloorGenerated`: spawn the players (one per `Party` member, each with its `PlayerSlot`
/// and `ControlledBy`) if there are none yet, otherwise move every player to
/// the new floor's start. Either way, send `Teleported` so smoothed visuals (camera, animation)
/// jump instead of swinging across the map.
///
/// Co-op: a player who fell on the last floor (`Dead`, or saved with no health) gets back up
/// here with `revived_health` (the survivors carried them down the stairs). In single-player
/// the run is already over when the only player falls, so this never happens there.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn place_players_on_new_floor(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    characters: Res<Registry<CharacterDef>>,
    races: Res<Registry<RaceDef>>,
    party: Option<Res<Party>>,
    mut players: Query<
        (
            Entity,
            Option<&PlayerSlot>,
            &mut Transform,
            Option<&mut WalkPath>,
            Option<&mut Velocity>,
            Option<&mut Health>,
            Has<Dead>,
        ),
        With<Player>,
    >,
    mut teleported: MessageWriter<Teleported>,
) {
    // Several floors in one frame (unlikely): only the last one matters.
    let Some(floor) = floors.read().last() else {
        return;
    };
    let Some(grid) = grid else {
        warn!("FloorGenerated for depth {} but no FloorGrid", floor.depth);
        return;
    };
    let Some(start) = player_start(&grid) else {
        warn!("floor {} has no walkable point to start on", floor.depth);
        return;
    };

    if players.is_empty() {
        // One player per party member; nobody chose (tests, `SKIP_MENU=1`): one player with
        // the run's character on any device.
        let members = match party.as_deref() {
            Some(party) if !party.members.is_empty() => party.members.clone(),
            _ => Party::solo(run.map_or(WANDERER, |run| run.character)).members,
        };
        let spots = start_points(&grid, start, members.len());
        for (index, (member, point)) in members.iter().zip(spots).enumerate() {
            let Some(def) = characters
                .get(member.character)
                .or_else(|| characters.get(WANDERER))
            else {
                error!(
                    "no CharacterDef for {}; can't spawn the player",
                    member.character
                );
                continue;
            };
            // The race gives the starting stats (a missing race only happens with broken
            // content, which validation reports at startup).
            let stats = races
                .get(def.race)
                .map_or([10; 5], |race| race.starting_stats);
            let slot = PlayerSlot(index as u8);
            let position = grid.world_pos(point);
            let player = commands
                .spawn(player_bundle(def, stats, position, point))
                .insert((slot, ControlledBy(member.device), PlaysCharacter(def.id)))
                .id();
            info!(
                "spawned {} ({}, {}) at point {} on floor {}",
                def.name,
                slot.label(),
                member.device.label(),
                point.0,
                floor.depth
            );
            teleported.write(Teleported { entity: player });
        }
        return;
    }

    // Sorted by slot so the same player gets the same spot every time.
    let mut sorted: Vec<_> = players.iter_mut().collect();
    sorted.sort_by_key(|(entity, slot, ..)| (slot.copied(), *entity));
    let spots = start_points(&grid, start, sorted.len());
    for ((entity, slot, mut transform, path, velocity, health, dead), point) in
        sorted.into_iter().zip(spots)
    {
        transform.translation = grid.world_pos(point);
        if let Some(mut path) = path {
            path.clear();
        }
        if let Some(mut velocity) = velocity {
            *velocity = Velocity::default();
        }
        // Whatever we were about to do belonged to the old floor.
        commands
            .entity(entity)
            .insert(FloorPos(point))
            .remove::<(PendingInteraction, ThrowMode)>();
        // Health is changed right away (not through `Commands`) so a save of this floor,
        // written this frame, already has the revived player.
        if let Some(mut health) = health
            && (dead || health.is_dead())
        {
            health.current = revived_health(health.max);
            commands.entity(entity).remove::<Dead>();
            info!(
                "{} gets back up on floor {}",
                slot.map_or("a player".to_string(), |s| s.label()),
                floor.depth
            );
        }
        teleported.write(Teleported { entity });
    }
}

/// Everything a new player entity starts with.
///
/// Other modules add their own parts when `Player` appears: progression adds `XpFatigue`,
/// inventory adds `QuickSlots`, `CarryLoad`, `ActiveGear`... Persistence may overwrite health,
/// stats, skills, inventory and gold right after, when continuing a saved run.
fn player_bundle(
    def: &CharacterDef,
    starting_stats: [u32; 5],
    position: Vec3,
    point: PointId,
) -> impl Bundle {
    (
        (
            Name::new(def.name),
            Player,
            crate::core::components::Model(def.model),
            crate::core::components::Motion(def.motion),
            Faction::Player,
            Race(def.race),
            Transform::from_translation(position),
            FloorPos(point),
            DespawnOnExit(AppState::InRun),
        ),
        (
            Health::new(def.max_health),
            BaseMaxHealth(def.max_health),
            MoveSpeed(def.move_speed),
            Stats::new(starting_stats),
            Level(1),
            Skills::default(),
            StatusEffects::default(),
            AgilityTraining::default(),
        ),
        (Inventory::default(), Equipment::default(), Gold::default()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::{Spawn, Terrain};

    fn floor() -> FloorGrid {
        let mut grid = FloorGrid::lattice(0, 3, 3);
        for id in grid.ids().collect::<Vec<_>>() {
            grid.point_mut(id).terrain = Terrain::Ground;
        }
        grid.finish();
        grid
    }

    #[test]
    fn players_start_at_the_player_start() {
        let mut grid = floor();
        let start = FloorGrid::lattice_id(3, 2, 2);
        grid.spawns.push(Spawn {
            point: start,
            kind: SpawnKind::PlayerStart,
        });
        assert_eq!(player_start(&grid), Some(start));
    }

    #[test]
    fn co_op_players_get_their_own_spots() {
        let grid = floor();
        let start = FloorGrid::lattice_id(3, 1, 1);
        let spots = start_points(&grid, start, 3);
        assert_eq!(spots[0], start);
        assert_ne!(spots[1], spots[0]);
        assert_ne!(spots[2], spots[1]);
    }
}
