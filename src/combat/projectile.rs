//! Projectiles: staff bolts, spell bolts, monster spit... They fly in a straight line and hit
//! the first valid target, the ground, or nothing (then fizzle out at their range or lifetime).

use bevy::prelude::*;

use super::rules::{BODY_HEIGHT, BODY_RADIUS, PROJECTILE_LAUNCH_HEIGHT, can_hurt, sane_damage};
use super::{DamageRequested, faction_or_neutral};
use crate::core::components::Dead;
use crate::core::components::{Faction, Health, Model};
use crate::core::grid::FloorGrid;
use crate::core::ids::ModelId;
use crate::core::messages::{DamageKind, Teleported};
use crate::core::states::AppState;
use crate::core::stats::Stat;

/// Radius of a projectile (meters), added to the target's body radius for hit checks.
pub const PROJECTILE_RADIUS: f32 = 0.15;
/// No projectile lives longer than this (seconds), whatever its speed and range.
pub const MAX_PROJECTILE_LIFETIME: f32 = 5.0;

/// A flying projectile. Combat moves it every gameplay tick.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Projectile {
    /// Who fired it (gets the credit, can't be hit by it).
    pub source: Entity,
    /// The shooter's faction, remembered in case the shooter dies while it flies.
    pub faction: Faction,
    /// World units per second (direction and speed).
    pub velocity: Vec3,
    /// Meters it can still travel.
    pub range_left: f32,
    /// Seconds it can still live.
    pub lifetime_left: f32,
    pub damage: f32,
    pub kind: DamageKind,
    pub trains: Option<Stat>,
}

/// Everything needed to launch a projectile.
pub(super) struct ProjectileSpec {
    pub source: Entity,
    pub faction: Faction,
    /// The shooter's position (feet). The projectile starts at chest height above it.
    pub origin: Vec3,
    /// What it's aimed at (feet position of a target, or a point on the ground).
    pub aim: Vec3,
    /// Horizontal deviation from the aim, in degrees (inaccuracy, from the combat RNG).
    pub spread_degrees: f32,
    pub speed: f32,
    pub range: f32,
    pub damage: f32,
    pub kind: DamageKind,
    pub trains: Option<Stat>,
    pub model: ModelId,
}

/// The unit direction a projectile flies in: from chest height above `origin` towards chest
/// height above `aim`, turned sideways by `spread_degrees`. Falls back to "forward" (+z) if the
/// aim is on top of the shooter, so it is always finite.
pub fn launch_direction(origin: Vec3, aim: Vec3, spread_degrees: f32) -> Vec3 {
    let up = Vec3::Y * PROJECTILE_LAUNCH_HEIGHT;
    let straight = ((aim + up) - (origin + up))
        .try_normalize()
        .unwrap_or(Vec3::Z);
    Quat::from_rotation_y(spread_degrees.to_radians()) * straight
}

pub(super) fn spawn_projectile(
    commands: &mut Commands,
    teleported: &mut MessageWriter<Teleported>,
    spec: ProjectileSpec,
) -> Entity {
    let direction = launch_direction(spec.origin, spec.aim, spec.spread_degrees);
    let speed = if spec.speed.is_finite() {
        spec.speed.max(0.1)
    } else {
        1.0
    };
    let range = if spec.range.is_finite() {
        spec.range.max(0.0)
    } else {
        0.0
    };
    // Long enough to cover the range (with some slack), but always bounded.
    let lifetime = (range / speed * 1.5 + 0.1).min(MAX_PROJECTILE_LIFETIME);
    let start = spec.origin + Vec3::Y * PROJECTILE_LAUNCH_HEIGHT;

    let entity = commands
        .spawn((
            Projectile {
                source: spec.source,
                faction: spec.faction,
                velocity: direction * speed,
                range_left: range,
                lifetime_left: lifetime,
                damage: sane_damage(spec.damage),
                kind: spec.kind,
                trains: spec.trains,
            },
            Model(spec.model),
            Transform::from_translation(start),
            DespawnOnExit(AppState::InRun),
        ))
        .id();
    // It appears out of nowhere: smoothed visuals should snap to it, not slide in.
    teleported.write(Teleported { entity });
    entity
}

/// Where along the segment `from → to` (0..1) a target at `center` (feet) is touched, if it is.
///
/// Checks the horizontal distance to the target's centre against the two radii, and that the
/// projectile is between the target's feet and the top of its body at that moment.
pub fn segment_hit(from: Vec3, to: Vec3, center: Vec3) -> Option<f32> {
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let (a, b, c) = (flat(from), flat(to), flat(center));
    let ab = b - a;
    let length_squared = ab.length_squared();
    // Closest point on the segment to the target (t = 0 when the projectile didn't move).
    let t = if length_squared > f32::EPSILON {
        ((c - a).dot(ab) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest = a + ab * t;
    if closest.distance(c) > BODY_RADIUS + PROJECTILE_RADIUS {
        return None;
    }
    let height = from.y + (to.y - from.y) * t;
    (center.y..=center.y + BODY_HEIGHT)
        .contains(&height)
        .then_some(t)
}

/// Moves projectiles, hits the first valid target on the way, and removes projectiles that hit
/// the ground, leave the floor, or run out of range or lifetime.
#[allow(clippy::type_complexity)]
pub(super) fn move_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut projectiles: Query<(Entity, &mut Transform, &mut Projectile)>,
    // `Without<Projectile>` proves to Bevy that these `Transform`s are never the ones borrowed
    // mutably above, so both queries can live in the same system.
    targets: Query<
        (Entity, &Transform, Option<&Faction>, &Health),
        (Without<Projectile>, Without<Dead>),
    >,
    mut hits: MessageWriter<DamageRequested>,
) {
    let dt = time.delta_secs();
    for (entity, mut transform, mut projectile) in &mut projectiles {
        let from = transform.translation;
        let step = projectile.velocity * dt;
        let to = from + step;

        // The first valid target along this tick's path.
        let first_hit = targets
            .iter()
            .filter(|(target, _, faction, health)| {
                *target != projectile.source
                    && !health.is_dead()
                    && can_hurt(projectile.faction, faction_or_neutral(*faction))
            })
            .filter_map(|(target, target_transform, ..)| {
                segment_hit(from, to, target_transform.translation).map(|t| (target, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));

        if let Some((target, _)) = first_hit {
            hits.write(DamageRequested {
                source: Some(projectile.source),
                target,
                amount: projectile.damage,
                kind: projectile.kind,
                trains: projectile.trains,
            });
            commands.entity(entity).despawn();
            continue;
        }

        transform.translation = to;
        projectile.range_left -= step.length();
        projectile.lifetime_left -= dt;

        let left_floor_or_hit_ground = grid.as_deref().is_some_and(|grid| {
            match grid.ground_height(to) {
                None => true,                  // off the island
                Some(ground) => to.y < ground, // into the ground or a cliff face
            }
        });
        if projectile.range_left <= 0.0
            || projectile.lifetime_left <= 0.0
            || left_floor_or_hit_ground
            || !to.is_finite()
        {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_along_the_segment() {
        let from = Vec3::new(0.0, 1.0, 0.0);
        let to = Vec3::new(0.0, 1.0, 2.0);
        // Target standing on the path.
        assert!(segment_hit(from, to, Vec3::new(0.0, 0.0, 1.0)).is_some());
        // Slightly to the side still counts (body radius).
        assert!(segment_hit(from, to, Vec3::new(0.5, 0.0, 1.0)).is_some());
        // Too far to the side.
        assert!(segment_hit(from, to, Vec3::new(1.0, 0.0, 1.0)).is_none());
        // Behind the shooter.
        assert!(segment_hit(from, to, Vec3::new(0.0, 0.0, -2.0)).is_none());
        // Standing on a ledge far above the bolt.
        assert!(segment_hit(from, to, Vec3::new(0.0, 3.2, 1.0)).is_none());
        // A zero-length step still checks the current position, without NaN.
        assert_eq!(segment_hit(from, from, Vec3::new(0.0, 0.0, 0.2)), Some(0.0));
    }

    #[test]
    fn closer_hits_come_first() {
        let from = Vec3::new(0.0, 1.0, 0.0);
        let to = Vec3::new(0.0, 1.0, 4.0);
        let near = segment_hit(from, to, Vec3::new(0.0, 0.0, 1.0)).unwrap();
        let far = segment_hit(from, to, Vec3::new(0.0, 0.0, 3.0)).unwrap();
        assert!(near < far);
    }

    #[test]
    fn launch_direction_is_finite_and_spread_turns_it() {
        let straight = launch_direction(Vec3::ZERO, Vec3::new(0.0, 0.0, 5.0), 0.0);
        assert!((straight - Vec3::Z).length() < 1e-5);
        let turned = launch_direction(Vec3::ZERO, Vec3::new(0.0, 0.0, 5.0), 90.0);
        assert!((turned - Vec3::X).length() < 1e-5);
        let degenerate = launch_direction(Vec3::ONE, Vec3::ONE, 0.0);
        assert!(degenerate.is_finite() && (degenerate.length() - 1.0).abs() < 1e-5);
        // Aiming uphill points the bolt upwards.
        let uphill = launch_direction(Vec3::ZERO, Vec3::new(0.0, 1.6, 4.0), 0.0);
        assert!(uphill.y > 0.0);
    }
}
