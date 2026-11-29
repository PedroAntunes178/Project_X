//! Dust kicked up by a dodge (task 36): a dash leaves a trail of small puffs behind the feet,
//! a roll a few puffs where it starts. Purely visual.
//!
//! A puff is a small low-poly ball that swells, rises a little and shrinks away
//! ([`DUST_SECS`]). All puffs share one mesh and one material, so a trail costs almost nothing.
//! The jitter that keeps puffs from looking stamped out is cosmetic, so it comes from the
//! clock, never from `RunRng` (see `CLAUDE.md`).

use bevy::prelude::*;

use crate::core::states::AppState;
use crate::player::api::{DodgeKind, DodgeStarted, Dodging};

/// How long one puff lives (seconds).
pub const DUST_SECS: f32 = 0.45;
/// A dash drops a puff this often (seconds).
const TRAIL_INTERVAL: f32 = 0.04;
/// Puffs a roll kicks up where it starts.
const ROLL_PUFFS: usize = 3;
/// Largest radius a puff reaches (meters).
const PUFF_RADIUS: f32 = 0.22;

/// One puff of dust: its age and how big it grows.
#[derive(Component, Debug, Clone, Copy)]
pub struct DustPuff {
    age: f32,
    size: f32,
}

/// The shared mesh and material (made on first use; `None` without asset storage, as in tests).
#[derive(Default)]
pub(super) struct DustLook(Option<(Handle<Mesh>, Handle<StandardMaterial>)>);

/// How big a puff is at `age` (0..1 of its size): swells quickly, then shrinks away.
pub fn puff_scale(age: f32) -> f32 {
    let t = (age / DUST_SECS).clamp(0.0, 1.0);
    if !t.is_finite() {
        return 0.0;
    }
    // Up to full size in the first fifth, then down to nothing.
    if t < 0.2 { t / 0.2 } else { (1.0 - t) / 0.8 }
}

/// A little cosmetic jitter (-1..1) from a number, so puffs aren't all alike.
fn jitter(x: f32) -> f32 {
    ((x * 12.9898).sin() * 43_758.547).rem_euclid(1.0) * 2.0 - 1.0
}

/// Spawns the puffs: a trail behind every dashing entity, a burst where a roll starts.
#[allow(clippy::too_many_arguments)]
pub(super) fn kick_up_dust(
    mut commands: Commands,
    time: Res<Time>,
    mut look: Local<DustLook>,
    mut last_puff: Local<f32>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut started: MessageReader<DodgeStarted>,
    dodgers: Query<(&Transform, &Dodging)>,
) {
    let now = time.elapsed_secs();
    let trail_due = now - *last_puff >= TRAIL_INTERVAL;
    let mut puffs: Vec<(Vec3, f32)> = Vec::new();
    for start in started.read() {
        if start.dodge.kind != DodgeKind::Roll {
            continue;
        }
        if let Ok((transform, _)) = dodgers.get(start.entity) {
            for i in 0..ROLL_PUFFS {
                let seed = now + i as f32;
                let side = Vec3::new(jitter(seed), 0.0, jitter(seed + 0.5)) * 0.25;
                puffs.push((transform.translation + side, 0.8 + 0.2 * jitter(seed + 0.7)));
            }
        }
    }
    if trail_due {
        for (transform, dodging) in &dodgers {
            if dodging.dodge.kind == DodgeKind::Dash && dodging.progress() < 0.9 {
                let seed = now + transform.translation.x;
                let behind = -dodging.direction * 0.2;
                let side = dodging.direction.cross(Vec3::Y) * 0.12 * jitter(seed);
                puffs.push((
                    transform.translation + behind + side,
                    0.7 + 0.3 * jitter(seed + 0.3),
                ));
            }
        }
        *last_puff = now;
    }
    if puffs.is_empty() {
        return;
    }
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (mesh, material) = look
        .0
        .get_or_insert_with(|| {
            let mesh = meshes.add(Sphere::new(1.0).mesh().uv(8, 6));
            let material = materials.add(StandardMaterial {
                base_color: Color::srgba(0.78, 0.72, 0.6, 0.55),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                ..default()
            });
            (mesh, material)
        })
        .clone();
    for (at, size) in puffs {
        commands.spawn((
            Name::new("Dust"),
            DustPuff { age: 0.0, size },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at + Vec3::Y * 0.08).with_scale(Vec3::ZERO),
            bevy::light::NotShadowCaster,
            DespawnOnExit(AppState::InRun),
        ));
    }
}

/// Grows, lifts and shrinks the puffs; despawns them when they're done.
pub(super) fn settle_dust(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut DustPuff, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.age += dt;
        if puff.age >= DUST_SECS || !puff.age.is_finite() {
            commands.entity(entity).despawn();
            continue;
        }
        transform.scale = Vec3::splat(PUFF_RADIUS * puff.size * puff_scale(puff.age));
        transform.translation.y += 0.4 * dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puffs_swell_then_vanish() {
        assert_eq!(puff_scale(0.0), 0.0);
        assert!((puff_scale(DUST_SECS * 0.2) - 1.0).abs() < 1e-5);
        assert!(puff_scale(DUST_SECS * 0.6) < 1.0);
        assert_eq!(puff_scale(DUST_SECS), 0.0);
        assert_eq!(puff_scale(f32::NAN), 0.0);
        for i in 0..100 {
            let j = jitter(i as f32 * 0.37);
            assert!((-1.0..=1.0).contains(&j));
        }
    }
}
