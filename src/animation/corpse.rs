//! Death collapse for creatures that are despawned when they die.
//!
//! Combat despawns a dead monster in the same fixed tick it writes `EntityDied`, and despawning
//! an entity despawns all its children too, visual included. To show it collapsing anyway, we
//! *rescue* the visual just before it goes:
//!
//! - An **observer** (a function Bevy runs immediately when something happens to an entity) on
//!   `Despawn<Model>` sees the entity while it still has all its components.
//! - It spawns a new *corpse* entity where the visual is, and moves the visual's children (the
//!   model's parts) and mesh over to it. These moves are queued as commands *before* the ones
//!   that despawn the children (Bevy queues those right after despawn observers run), so they
//!   happen first and the parts survive.
//! - `animate_corpses` then collapses the corpse (sinks, tilts away from the killing blow,
//!   squashes, droops the head and arms) and despawns it after `CORPSE_SECS`.
//!
//! Dead *players* aren't despawned (they get `Dead`); their `Animator` collapses them in place.
//!
//! Skinned creatures (animated by clips, `clips.rs`) keep playing: their visual's animation
//! player moves to the corpse with the bones and plays the death clip. Their corpse doesn't
//! collapse procedurally; it only stays a little longer ([`SKINNED_CORPSE_SECS`]) and shrinks
//! away at the end.

use bevy::prelude::*;

use super::animator::{Animator, arm_hang};
use super::api::Remains;
use super::safety::{clamp_tilt, finite_transform, max_tilt, tilt_rotation};
use crate::core::components::{Health, Model};
use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::rigs::RigTemplate;
use crate::core::states::AppState;

/// How long a corpse stays before it disappears (seconds).
pub const CORPSE_SECS: f32 = 1.6;
/// How long the corpse of a skinned creature stays: long enough for its death clip.
pub const SKINNED_CORPSE_SECS: f32 = 2.6;
/// The corpse shrinks away during the last part of its life (seconds).
const FADE_SECS: f32 = 0.4;

/// A collapsing visual left behind by a dead creature. Purely visual.
#[derive(Component, Debug, Clone)]
pub struct Corpse {
    elapsed: f32,
    /// World transform of the corpse at the moment of death (at the creature's feet).
    start: Transform,
    /// Which way it falls (horizontal unit vector).
    fall: Vec3,
    height: f32,
    collapse: SecondOrder<f32>,
    /// Parts that go limp: (entity, local transform at death, how it droops).
    limp: Vec<(Entity, Transform, Quat)>,
    /// Skinned: its death clip plays; no procedural collapse.
    skinned: bool,
}

impl Corpse {
    fn new(start: Transform, fall: Vec3, height: f32, body: MotionParams) -> Self {
        Self {
            elapsed: 0.0,
            start,
            fall: Vec3::new(fall.x, 0.0, fall.z)
                .try_normalize()
                .unwrap_or(Vec3::NEG_Z),
            height: if height.is_finite() {
                height.clamp(0.2, 4.0)
            } else {
                1.0
            },
            collapse: SecondOrder::new(body, 0.0),
            limp: Vec::new(),
            skinned: false,
        }
    }

    /// The corpse's world transform after `dt` more seconds, or `None` when it should go.
    pub fn update(&mut self, dt: f32) -> Option<Transform> {
        self.elapsed += dt.max(0.0);
        let lifetime = if self.skinned {
            SKINNED_CORPSE_SECS
        } else {
            CORPSE_SECS
        };
        if self.elapsed >= lifetime {
            return None;
        }
        let fade = ((lifetime - self.elapsed) / FADE_SECS).clamp(0.0, 1.0);
        if self.skinned {
            return Some(finite_transform(Transform {
                scale: Vec3::splat(fade.max(0.01)),
                ..self.start
            }));
        }
        let c = self.collapse.update(dt, 1.0).clamp(0.0, 1.2);
        let tilt = clamp_tilt(
            tilt_rotation(Vec2::new(self.fall.x, self.fall.z) * max_tilt() * c),
            max_tilt(),
        );
        let squash = 1.0 - 0.3 * c;
        Some(finite_transform(Transform {
            translation: self.start.translation - Vec3::Y * (self.height * 0.25 * c),
            rotation: tilt * self.start.rotation,
            scale: Vec3::new(1.0 / squash.sqrt(), squash, 1.0 / squash.sqrt()) * fade.max(0.01),
        }))
    }
}

/// Observer: a creature with a `Model` is being despawned. If it died, leave a corpse.
///
/// `On<Despawn<Model>>` runs for every despawned entity that has a `Model`, including at the end
/// of a run, so we only act when its `Health` is at 0 and the run is still going.
#[allow(clippy::type_complexity)]
pub(super) fn leave_corpse(
    despawned: On<Despawn<Model>>,
    mut commands: Commands,
    creatures: Query<(&Animator, &Transform, &Health, Option<&Name>)>,
    visuals: Query<(
        Option<&Children>,
        Option<&Mesh3d>,
        Option<&MeshMaterial3d<StandardMaterial>>,
    )>,
    state: Option<Res<State<AppState>>>,
) {
    let Ok((animator, transform, health, name)) = creatures.get(despawned.entity) else {
        return;
    };
    if !health.is_dead() || state.is_some_and(|s| *s.get() != AppState::InRun) {
        return;
    }
    let Some(visual) = animator.visual() else {
        return;
    };
    let Ok((children, mesh, material)) = visuals.get(visual.entity) else {
        return;
    };

    // The corpse sits where the animated visual was, pivoting at the creature's feet; its
    // child holds the model at the visual's rest transform.
    let start = transform.mul_transform(animator.last_offset());
    let mut corpse = Corpse::new(
        start,
        animator.last_hit_away(),
        animator.height(),
        animator.profile().body,
    );
    corpse.skinned = animator.template == RigTemplate::Skinned;
    // Head and arms go limp; arms fall outwards (each to its own side), starting from where
    // they hang (a biped's arms are modelled in a T-pose, see `arm_hang`).
    if let Some(rig) = animator.rig().filter(|_| !corpse.skinned) {
        let droops = [
            (rig.head, Quat::IDENTITY, Quat::from_rotation_x(0.6)),
            (
                rig.arm_left,
                arm_hang(rig.template, 1.0),
                Quat::from_rotation_z(0.5),
            ),
            (
                rig.arm_right,
                arm_hang(rig.template, -1.0),
                Quat::from_rotation_z(-0.5),
            ),
        ];
        for (part, hang, droop) in droops {
            if let Some(part) = part {
                let at_death = Transform {
                    rotation: hang * part.rest.rotation,
                    ..part.rest
                };
                corpse.limp.push((part.entity, at_death, droop));
            }
        }
    }
    let name = name.map_or("creature".to_string(), |n| n.to_string());
    let root = commands
        .spawn((
            Name::new(format!("Corpse of {name}")),
            start,
            Visibility::default(),
            corpse,
            Remains,
            DespawnOnExit(AppState::InRun),
        ))
        .id();
    let mut model = commands.spawn((visual.rest, Visibility::default(), ChildOf(root)));
    if let Some(mesh) = mesh {
        model.insert(mesh.clone());
    }
    if let Some(material) = material {
        model.insert(material.clone());
    }
    let model = model.id();
    for child in children.into_iter().flatten() {
        commands.entity(*child).insert(ChildOf(model));
    }
}

/// Collapses corpses and despawns them when their time is up.
pub(super) fn animate_corpses(
    mut commands: Commands,
    time: Res<Time>,
    mut corpses: Query<(Entity, &mut Corpse, &mut Transform)>,
    mut parts: Query<&mut Transform, Without<Corpse>>,
) {
    let dt = time.delta_secs();
    for (entity, mut corpse, mut transform) in &mut corpses {
        match corpse.update(dt) {
            Some(next) => *transform = next,
            None => {
                commands.entity(entity).despawn();
                continue;
            }
        }
        let limpness = (corpse.elapsed / 0.4).min(1.0);
        for (part, rest, droop) in &corpse.limp {
            if let Ok(mut t) = parts.get_mut(*part) {
                t.rotation = Quat::IDENTITY.slerp(*droop, limpness) * rest.rotation;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corpses_collapse_within_limits_and_go_away() {
        let mut corpse = Corpse::new(
            Transform::from_xyz(1.0, 2.0, 3.0),
            Vec3::X,
            1.8,
            MotionParams::BOUNCY,
        );
        let mut frames = 0;
        while let Some(t) = corpse.update(1.0 / 60.0) {
            frames += 1;
            assert!(t.translation.is_finite() && t.rotation.is_finite());
            assert!(super::super::safety::tilt_of(t.rotation) <= max_tilt() + 1e-3);
            assert!(t.translation.distance(Vec3::new(1.0, 2.0, 3.0)) < 1.5);
        }
        assert!((frames as f32 / 60.0 - CORPSE_SECS).abs() < 0.05);
    }
}
