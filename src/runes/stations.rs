//! Rune desks (city) and ancient rune stones (field): spawning them from the floor's spawn list
//! and opening the desk window when a player interacts with one.

use bevy::prelude::*;

use super::requests::{Hostiles, STATION_REACH_SLACK};
use super::window::{show_notice, spawn_desk_window};
use crate::content::stations::station_model;
use crate::core::components::{
    FloorPos, Interactable, ModalWindow, Model, Player, SpawnIndex, Station,
};
use crate::core::grid::{FloorGrid, SpawnKind, StationKind};
use crate::core::messages::{FloorGenerated, InteractIntent, Teleported};
use crate::core::states::AppState;

/// How close (meters, on the ground) a player walks before using a rune desk.
pub const DESK_REACH: f32 = 1.8;

/// Marks a rune desk/stone spawned by this module (so a new floor can clear the old ones
/// without touching other modules' stations).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct RuneDesk;

/// The bundle of a rune desk (city quality) or ancient rune stone (field quality) at `position`.
/// Also used by the demo.
pub fn rune_desk_bundle(station: Station, position: Vec3) -> impl Bundle {
    let name = match station.quality {
        crate::core::grid::StationQuality::City => "Rune Desk",
        crate::core::grid::StationQuality::Field => "Ancient Rune Stone",
    };
    (
        Name::new(name),
        RuneDesk,
        station,
        Model(station_model(station.kind, station.quality)),
        Interactable { radius: DESK_REACH },
        Transform::from_translation(position),
        DespawnOnExit(AppState::InRun),
    )
}

/// On `FloorGenerated`: remove the old floor's desks, then spawn one entity per
/// `SpawnKind::Station { kind: RuneDesk, .. }`. (Cauldrons and campfires are crafting's.)
pub(super) fn spawn_rune_desks(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    old: Query<Entity, With<RuneDesk>>,
    mut teleported: MessageWriter<Teleported>,
) {
    let Some(floor) = floors.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(grid) = grid else {
        return;
    };
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let SpawnKind::Station {
            kind: StationKind::RuneDesk,
            quality,
        } = spawn.kind
        else {
            continue;
        };
        let station = Station {
            kind: StationKind::RuneDesk,
            quality,
        };
        let entity = commands
            .spawn((
                rune_desk_bundle(station, grid.world_pos(spawn.point)),
                FloorPos(spawn.point),
                SpawnIndex(index as u32),
            ))
            .id();
        teleported.write(Teleported { entity });
        debug!(
            "floor {}: rune desk ({quality:?}) at {:?}",
            floor.depth, spawn.point
        );
    }
}

/// `InteractIntent` on a rune desk (or, with no target, the nearest one in reach) opens the
/// desk window for that player. Refused with a short notice while a hostile is near. Only one
/// window is open at a time, so nothing happens while another `ModalWindow` is up.
#[allow(clippy::too_many_arguments)]
pub(super) fn open_rune_desks(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    desks: Query<(Entity, &Station, &Transform, &Interactable), With<RuneDesk>>,
    players: Query<&Transform, With<Player>>,
    windows: Query<(), With<ModalWindow>>,
    hostiles: Hostiles,
) {
    let mut opened = false;
    for intent in intents.read() {
        let Ok(actor) = players.get(intent.actor) else {
            continue; // only players use the desk window
        };
        let actor_pos = actor.translation;
        let reach = |(_, _, t, i): &(Entity, &Station, &Transform, &Interactable)| {
            t.translation.xz().distance(actor_pos.xz()) <= i.radius + STATION_REACH_SLACK
        };
        let desk = match intent.target {
            Some(target) => desks.get(target).ok().filter(reach),
            // "Interact with what's nearest": the closest desk in reach, if any. (Another
            // module may own a closer interactable; then this simply finds no desk.)
            None => desks.iter().filter(reach).min_by(|a, b| {
                let da = a.2.translation.distance(actor_pos);
                let db = b.2.translation.distance(actor_pos);
                da.total_cmp(&db)
            }),
        };
        let Some((entity, station, ..)) = desk else {
            continue;
        };
        if opened || !windows.is_empty() {
            continue;
        }
        if hostiles.near(actor_pos) {
            show_notice(&mut commands, "You can't do that with enemies near.");
            continue;
        }
        spawn_desk_window(&mut commands, intent.actor, entity, *station);
        opened = true;
    }
}
