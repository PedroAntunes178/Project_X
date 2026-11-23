//! Placed 3D loops: crafting stations (cauldron bubbling, campfire crackle, rune desk hum) and
//! water near the listener.
//!
//! Every frame the nearest few sources within range play (`rules::choose_placed_loops`); the
//! others fade out. Water is one emitter that sits on the liquid point nearest to the listener,
//! so walking along a river keeps it beside you without a loop per point.

use std::collections::HashMap;

use bevy::prelude::*;

use super::playback::{Fade, PlayingSound, SoundSpawner};
use super::rules;
use crate::content::sounds::AMBIENCE_WATER;
use crate::core::components::Station;
use crate::core::grid::{FloorGrid, Terrain};
use crate::core::ids::SoundId;

/// Positions of the current floor's liquid points (rivers, lakes, fords), rebuilt when the
/// floor changes.
#[derive(Resource, Debug, Default)]
pub struct LiquidSpots(pub Vec<Vec3>);

/// What a placed loop belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopSource {
    Station(Entity),
    Water,
}

/// The placed loops playing now.
#[derive(Resource, Debug, Default)]
pub struct PlacedLoops(pub HashMap<LoopSource, Entity>);

/// Rebuilds `LiquidSpots` when a new `FloorGrid` arrives.
pub fn collect_liquid_spots(grid: Option<Res<FloorGrid>>, mut spots: ResMut<LiquidSpots>) {
    let Some(grid) = grid else {
        spots.0.clear();
        return;
    };
    if !grid.is_changed() {
        return;
    }
    spots.0 = grid
        .ids()
        .filter(|&id| matches!(grid.terrain(id), Terrain::Liquid | Terrain::ShallowLiquid))
        .map(|id| grid.world_pos(id))
        .collect();
}

/// Starts, moves and fades out placed loops around the listener.
pub fn update_placed_loops(
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    stations: Query<(Entity, &Station, Ref<GlobalTransform>)>,
    spots: Res<LiquidSpots>,
    mut loops: ResMut<PlacedLoops>,
    mut spawner: SoundSpawner,
    mut sounds: Query<(&mut Transform, &mut Fade), With<PlayingSound>>,
) {
    let Some(ear) = listener.iter().next().map(GlobalTransform::translation) else {
        return;
    };

    // Every candidate: what it is, which loop it plays, and where.
    let mut candidates: Vec<(LoopSource, SoundId, Vec3)> = stations
        .iter()
        // A station spawned this frame is still at the origin until Bevy propagates its
        // transform (in `PostUpdate`): `Ref` tells us it was just added, so wait a frame.
        .filter(|(_, _, transform)| !transform.is_added())
        .filter_map(|(entity, station, transform)| {
            let sound = rules::station_loop(station.kind)?;
            Some((LoopSource::Station(entity), sound, transform.translation()))
        })
        .collect();
    let nearest_water = spots
        .0
        .iter()
        .copied()
        .min_by(|a, b| a.distance_squared(ear).total_cmp(&b.distance_squared(ear)));
    if let Some(water) = nearest_water {
        candidates.push((LoopSource::Water, AMBIENCE_WATER, water));
    }

    let positions: Vec<Vec3> = candidates.iter().map(|(_, _, pos)| *pos).collect();
    let chosen: Vec<(LoopSource, SoundId, Vec3)> = rules::choose_placed_loops(ear, &positions)
        .into_iter()
        .map(|i| candidates[i])
        .collect();

    // Fade out loops that are no longer chosen (out of range, or their station is gone).
    loops.0.retain(|source, entity| {
        let keep = chosen.iter().any(|(s, _, _)| s == source);
        if !keep && let Ok((_, mut fade)) = sounds.get_mut(*entity) {
            fade.out(rules::PLACED_LOOP_FADE_SECS);
        }
        keep
    });

    // Start new ones; keep the water emitter on the nearest liquid point.
    for (source, sound, position) in chosen {
        match loops.0.get(&source) {
            Some(&entity) => {
                if let Ok((mut transform, _)) = sounds.get_mut(entity) {
                    transform.translation = position;
                } else {
                    // Its entity is gone (e.g. despawned with the floor): start again.
                    loops.0.remove(&source);
                }
            }
            None => {
                if let Some(entity) =
                    spawner.spawn(sound, Some(position), Some(rules::PLACED_LOOP_FADE_SECS))
                {
                    loops.0.insert(source, entity);
                }
            }
        }
    }
}

/// Leaving a run fades out every placed loop.
pub fn stop_placed_loops(mut loops: ResMut<PlacedLoops>, mut fades: Query<&mut Fade>) {
    for (_, entity) in loops.0.drain() {
        if let Ok(mut fade) = fades.get_mut(entity) {
            fade.out(rules::PLACED_LOOP_FADE_SECS);
        }
    }
}
