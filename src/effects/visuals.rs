//! Placeholder visuals: a small marker floating above an entity per active status, and the puddle
//! a thrown potion leaves. Runs in `Update` (visuals clock); time is virtual, so it stops while
//! the game is paused or frozen.
//!
//! Gameplay code never builds meshes: we spawn entities with `Model(...)` and the `art` module
//! gives them a mesh. Status markers use the model with the same id as the status (registered
//! in `content/statuses.rs`); statuses without one show nothing.

use bevy::prelude::*;

use super::{PotionSplash, StatusIndicator};
use crate::core::components::Model;
use crate::core::ids::{ModelId, StatusId};
use crate::core::models::ModelDef;
use crate::core::registry::Registry;
use crate::core::status::StatusEffects;

/// How high above the entity's origin (its feet) the markers float.
const INDICATOR_HEIGHT: f32 = 2.3;
/// Markers sit side by side this far apart.
const INDICATOR_SPACING: f32 = 0.3;
/// Gentle bobbing: amplitude (world units) and speed (radians per second).
const BOB_AMPLITUDE: f32 = 0.06;
const BOB_SPEED: f32 = 3.0;
/// How long a splash stays visible.
const SPLASH_SECS: f32 = 0.6;

/// The marker model for a status, if content registered one.
fn indicator_model(models: &Registry<ModelDef>, status: StatusId) -> Option<ModelId> {
    let id = ModelId(status.0);
    models.contains(id).then_some(id)
}

/// Keeps one marker child per active status and lays them out in a row above the head.
///
/// `Children` is the list of child entities Bevy maintains for a parent (children are spawned
/// with `with_child` / `ChildOf`). Children move with their parent; their `Transform` is
/// relative to it.
pub(super) fn sync_status_indicators(
    mut commands: Commands,
    time: Res<Time>,
    models: Res<Registry<ModelDef>>,
    // Only entities that are drawn (`Visibility`) get markers.
    bearers: Query<(Entity, &StatusEffects, Option<&Children>), With<Visibility>>,
    mut indicators: Query<(&StatusIndicator, &mut Transform)>,
) {
    let bob = (time.elapsed_secs() * BOB_SPEED).sin() * BOB_AMPLITUDE;
    for (bearer, statuses, children) in &bearers {
        // Statuses that should have a marker, in a stable order (the order they were applied).
        let wanted: Vec<(StatusId, ModelId)> = statuses
            .active
            .iter()
            .filter_map(|s| indicator_model(&models, s.status).map(|m| (s.status, m)))
            .collect();
        let slot = |index: usize| {
            let offset = (index as f32 - (wanted.len() as f32 - 1.0) / 2.0) * INDICATOR_SPACING;
            Vec3::new(offset, INDICATOR_HEIGHT + bob, 0.0)
        };

        // Existing markers: remove the stale ones, move the others into place.
        let mut shown = Vec::new();
        for &child in children.into_iter().flatten() {
            let Ok((indicator, mut transform)) = indicators.get_mut(child) else {
                continue;
            };
            match wanted
                .iter()
                .position(|(status, _)| *status == indicator.status)
            {
                Some(index) => {
                    transform.translation = slot(index);
                    shown.push(indicator.status);
                }
                None => commands.entity(child).despawn(),
            }
        }

        // Missing markers.
        for (index, (status, model)) in wanted.iter().enumerate() {
            if !shown.contains(status) {
                commands.entity(bearer).with_child((
                    StatusIndicator { status: *status },
                    Model(*model),
                    Transform::from_translation(slot(index)),
                ));
            }
        }
    }
}

/// Splashes spread out a little and sink away, then disappear.
pub(super) fn fade_splashes(
    mut commands: Commands,
    time: Res<Time>,
    mut splashes: Query<(Entity, &mut PotionSplash, &mut Transform)>,
) {
    for (entity, mut splash, mut transform) in &mut splashes {
        splash.age_secs += time.delta_secs();
        let t = splash.age_secs / SPLASH_SECS;
        if t >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let spread = splash.radius * (0.8 + 0.2 * t);
        transform.scale = Vec3::new(spread, (1.0 - t).max(0.05), spread);
    }
}
