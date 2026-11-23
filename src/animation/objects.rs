//! Objects that move: chest lids swinging open, loot popping out and settling, the cauldron's
//! potion surface wobbling.
//!
//! These animate the object's visual child (or one of its parts), never the object entity.
//!
//! **Triggers.** Cauldrons are recognised by `core::components::Station`. Opening a chest and
//! dropping loot have no shared component or message yet, so this module defines two small
//! marker components, `Opened` and `LootPop`, that the chests module (task 16) can add.
//! They belong in `core::components` (proposed in the task summary); until then they live here.

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;

use super::equipment::EquipmentPiece;
use super::safety::{clamp_offset, finite_transform};
use crate::core::components::{Model, Station};
use crate::core::grid::StationKind;
use crate::core::motion::{MotionParams, SecondOrder};

/// Put on a chest (or anything with a lid) when it opens. A part named `Lid` swings open
/// (around its pivot, which should be the hinge); a model without one hops instead.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Opened;

/// Put on a dropped item when it appears: it pops out of `from` (world position, e.g. the
/// chest) in a bouncy arc and settles where the entity is.
#[derive(Component, Debug, Clone, Copy)]
pub struct LootPop {
    pub from: Vec3,
}

/// Name of the lid part on chest models.
pub const LID_PART: &str = "Lid";
/// Name of a potion surface part on cauldron models. Without it, mesh primitives whose
/// material is called `Potion` or `PotionBubble` are used (as in `cauldron.glb`).
pub const SURFACE_PART: &str = "Surface";

/// How far a lid opens (radians, backwards around its X axis).
const LID_OPEN_ANGLE: f32 = 1.9;
/// Lid motion: swings quickly, bounces against its hinge a couple of times.
const LID_MOTION: MotionParams = MotionParams::new(2.2, 0.3, 1.2);
/// How long a loot pop takes before the item rests (seconds).
const POP_SECS: f32 = 2.0;
/// How high loot flies when it pops out (meters).
const POP_HEIGHT: f32 = 0.7;

/// Candidates for an object's visual child: is it a scene root, is it a mesh? (Status markers
/// and equipment are `Model`s / `EquipmentPiece`s of their own and are skipped.)
type Visuals<'w, 's> =
    Query<'w, 's, (Has<WorldAssetRoot>, Has<Mesh3d>), (Without<Model>, Without<EquipmentPiece>)>;

/// The visual child of an object (a mesh or scene root that isn't another model).
fn find_visual(entity_children: Option<&Children>, visuals: &Visuals) -> Option<Entity> {
    entity_children?
        .iter()
        .find(|child| visuals.get(*child).is_ok_and(|(scene, mesh)| scene || mesh))
}

/// A lid opening (or a whole-model hop when there's no lid).
#[derive(Component, Debug, Clone)]
pub struct LidMotion {
    target: Entity,
    rest: Transform,
    has_lid: bool,
    spring: SecondOrder<f32>,
    elapsed: f32,
}

/// Starts lid motions for newly `Opened` objects once their model is there.
#[allow(clippy::type_complexity)]
pub(super) fn start_lids(
    mut commands: Commands,
    opened: Query<(Entity, Option<&Children>), (With<Opened>, Without<LidMotion>)>,
    visuals: Visuals,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
) {
    for (entity, own_children) in &opened {
        let Some(visual) = find_visual(own_children, &visuals) else {
            continue;
        };
        let lid = children
            .iter_descendants(visual)
            .find(|e| names.get(*e).is_ok_and(|n| n.as_str() == LID_PART));
        // A scene that hasn't spawned yet: wait for it.
        if lid.is_none()
            && visuals.get(visual).is_ok_and(|(scene, _)| scene)
            && !children.contains(visual)
        {
            continue;
        }
        let target = lid.unwrap_or(visual);
        let mut spring = SecondOrder::new(
            if lid.is_some() {
                LID_MOTION
            } else {
                MotionParams::BOUNCY
            },
            0.0,
        );
        if lid.is_none() {
            spring.reset(-0.25); // squashed, it springs back up
        }
        commands.entity(entity).insert(LidMotion {
            target,
            rest: transforms.get(target).copied().unwrap_or_default(),
            has_lid: lid.is_some(),
            spring,
            elapsed: 0.0,
        });
    }
}

pub(super) fn animate_lids(
    time: Res<Time>,
    mut lids: Query<&mut LidMotion>,
    mut transforms: Query<&mut Transform, Without<LidMotion>>,
) {
    let dt = time.delta_secs();
    for mut lid in &mut lids {
        lid.elapsed += dt;
        let Ok(mut transform) = transforms.get_mut(lid.target) else {
            continue;
        };
        if lid.has_lid {
            let angle = lid.spring.update(dt, LID_OPEN_ANGLE).clamp(-0.2, 2.6);
            // Turning by -angle around X lifts the front (+Z) of the lid up and back.
            transform.rotation = Quat::from_rotation_x(-angle) * lid.rest.rotation;
        } else if lid.elapsed < 2.0 {
            let s = lid.spring.update(dt, 0.0).clamp(-0.4, 0.4);
            let wide = 1.0 / (1.0 + s).max(0.1).sqrt();
            *transform = finite_transform(Transform {
                scale: lid.rest.scale * Vec3::new(wide, 1.0 + s, wide),
                ..lid.rest
            });
        }
    }
}

/// A dropped item popping out and settling.
#[derive(Component, Debug, Clone)]
pub struct PopMotion {
    visual: Entity,
    rest: Transform,
    elapsed: f32,
    /// Offset from the item to where it popped out of (local, shrinks to zero).
    offset: SecondOrder<Vec3>,
    scale: SecondOrder<f32>,
}

pub(super) fn start_pops(
    mut commands: Commands,
    popping: Query<(Entity, &LootPop, &GlobalTransform, Option<&Children>), Without<PopMotion>>,
    visuals: Visuals,
    transforms: Query<&Transform>,
) {
    for (entity, pop, global, own_children) in &popping {
        let Some(visual) = find_visual(own_children, &visuals) else {
            continue;
        };
        let start = global.affine().inverse().transform_point3(pop.from);
        let start = if start.is_finite() {
            clamp_offset(start)
        } else {
            Vec3::ZERO
        };
        let mut offset = SecondOrder::new(MotionParams::BOUNCY, Vec3::ZERO);
        offset.reset(start);
        let mut scale = SecondOrder::new(MotionParams::BOUNCY, 1.0);
        scale.reset(0.2);
        commands.entity(entity).insert(PopMotion {
            visual,
            rest: transforms.get(visual).copied().unwrap_or_default(),
            elapsed: 0.0,
            offset,
            scale,
        });
    }
}

pub(super) fn animate_pops(
    mut commands: Commands,
    time: Res<Time>,
    mut pops: Query<(Entity, &mut PopMotion)>,
    mut transforms: Query<&mut Transform, Without<PopMotion>>,
) {
    let dt = time.delta_secs();
    for (entity, mut pop) in &mut pops {
        pop.elapsed += dt;
        let Ok(mut transform) = transforms.get_mut(pop.visual) else {
            continue;
        };
        if pop.elapsed >= POP_SECS {
            *transform = pop.rest;
            commands.entity(entity).remove::<(PopMotion, LootPop)>();
            continue;
        }
        let offset = pop.offset.update(dt, Vec3::ZERO);
        let scale = pop.scale.update(dt, 1.0).clamp(0.05, 2.0);
        // An arc on top of the spring: up and down once during the first half second.
        let t = (pop.elapsed / 0.5).min(1.0);
        let arc = Vec3::Y * (POP_HEIGHT * (t * std::f32::consts::PI).sin());
        *transform = finite_transform(Transform {
            translation: pop.rest.translation + clamp_offset(offset + arc),
            rotation: Quat::from_rotation_y(pop.elapsed * 6.0 * (1.0 - t)) * pop.rest.rotation,
            scale: pop.rest.scale * scale,
        });
    }
}

/// A cauldron's potion surface wobbling.
#[derive(Component, Debug, Clone)]
pub struct SurfaceWobble {
    /// (surface entity, its rest transform, wobble pivot in its local space).
    surfaces: Vec<(Entity, Transform, Vec3)>,
    tilt: SecondOrder<Vec2>,
    target: Vec2,
    next_kick: f32,
    elapsed: f32,
}

/// Finds the potion surface of every cauldron once its model has spawned.
#[allow(clippy::type_complexity)]
pub(super) fn find_surfaces(
    mut commands: Commands,
    stations: Query<(Entity, &Station, Option<&Children>), Without<SurfaceWobble>>,
    visuals: Visuals,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
    aabbs: Query<&Aabb>,
) {
    for (entity, station, own_children) in &stations {
        if station.kind != StationKind::Cauldron {
            continue;
        }
        let Some(visual) = find_visual(own_children, &visuals) else {
            continue;
        };
        let descendants: Vec<Entity> = children.iter_descendants(visual).collect();
        let named = |predicate: &dyn Fn(&str) -> bool| -> Vec<Entity> {
            descendants
                .iter()
                .copied()
                .filter(|e| names.get(*e).is_ok_and(|n| predicate(n.as_str())))
                .collect()
        };
        let mut found = named(&|n| n == SURFACE_PART);
        if found.is_empty() {
            found = named(&|n| n.ends_with(".Potion") || n.ends_with(".PotionBubble"));
        }
        // Wobble around the middle of the surface: its bounding box (Bevy adds `Aabb` to mesh
        // entities a frame after they appear), or its own origin.
        if found.is_empty()
            || found.iter().any(|e| {
                !aabbs.contains(*e) && names.get(*e).is_ok_and(|n| n.as_str() != SURFACE_PART)
            })
        {
            continue; // not spawned, or bounding boxes not computed yet
        }
        let surfaces = found
            .into_iter()
            .map(|e| {
                let pivot = aabbs.get(e).map_or(Vec3::ZERO, |a| Vec3::from(a.center));
                (e, transforms.get(e).copied().unwrap_or_default(), pivot)
            })
            .collect();
        commands.entity(entity).insert(SurfaceWobble {
            surfaces,
            tilt: SecondOrder::new(MotionParams::BOUNCY, Vec2::ZERO),
            target: Vec2::ZERO,
            next_kick: 0.0,
            elapsed: (entity.to_bits() % 100) as f32 * 0.1,
        });
    }
}

/// Every so often the surface gets a small random nudge; the bouncy spring makes it slosh.
pub(super) fn wobble_surfaces(
    time: Res<Time>,
    mut cauldrons: Query<&mut SurfaceWobble>,
    mut transforms: Query<&mut Transform, Without<SurfaceWobble>>,
) {
    let dt = time.delta_secs();
    for mut wobble in &mut cauldrons {
        wobble.elapsed += dt;
        if wobble.elapsed >= wobble.next_kick {
            // Cheap cosmetic noise from time (never the run's RNG: this can't affect gameplay).
            let now = wobble.elapsed;
            let noise = |k: f32| ((now * 12.9898 + k).sin() * 43_758.547).fract();
            wobble.target = Vec2::new(noise(1.0) - 0.5, noise(7.0) - 0.5) * 0.12;
            wobble.next_kick = wobble.elapsed + 0.5 + noise(3.0).abs() * 0.8;
        } else {
            wobble.target *= 0.9_f32.powf(dt * 60.0);
        }
        let target = wobble.target;
        let tilt = wobble.tilt.update(dt, target);
        let bubble = (wobble.elapsed * 3.1).sin() * 0.04;
        let surfaces = wobble.surfaces.clone();
        for (entity, rest, pivot) in surfaces {
            let Ok(mut transform) = transforms.get_mut(entity) else {
                continue;
            };
            // Tilt and swell around the pivot: move the pivot to the origin, turn and scale,
            // move back.
            let around_pivot = Affine3A::from_translation(pivot)
                * Affine3A::from_quat(
                    Quat::from_rotation_x(tilt.y) * Quat::from_rotation_z(-tilt.x),
                )
                * Affine3A::from_scale(Vec3::new(1.0, 1.0 + bubble, 1.0))
                * Affine3A::from_translation(-pivot);
            let matrix = rest.compute_affine() * around_pivot;
            *transform = finite_transform(Transform::from_matrix(Mat4::from(matrix)));
        }
    }
}
