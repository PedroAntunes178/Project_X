//! Last line of defence against "it flew off to infinity" bugs.
//!
//! Every frame, any entity whose `Transform` became non-finite (NaN, infinity) or absurdly far
//! from the world origin is put back where it last was valid, and the problem is logged once per
//! entity with its name. The log line also ends up in F9 bug reports, so these bugs get noticed
//! instead of a creature silently vanishing. Other guards (`motion.rs`, `ik.rs`) should make
//! this almost never trigger.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

/// Anything farther than this from the origin (meters) is treated as broken. Floors are at most
/// a couple of hundred meters across.
pub const MAX_WORLD_EXTENT: f32 = 10_000.0;

#[derive(Default)]
pub(super) struct SanityMemory {
    last_good: HashMap<Entity, Vec3>,
    reported: HashSet<Entity>,
}

fn is_sane(transform: &Transform) -> bool {
    transform.translation.is_finite()
        && transform.translation.length() < MAX_WORLD_EXTENT
        && transform.rotation.is_finite()
        && transform.scale.is_finite()
}

/// Repairs broken transforms (see the module docs). Runs in `Last`, after everything moved.
pub(super) fn repair_broken_transforms(
    mut memory: Local<SanityMemory>,
    mut transforms: Query<(Entity, &mut Transform, Option<&Name>), Changed<Transform>>,
    mut removed: RemovedComponents<Transform>,
) {
    for entity in removed.read() {
        memory.last_good.remove(&entity);
        memory.reported.remove(&entity);
    }
    for (entity, mut transform, name) in &mut transforms {
        if is_sane(&transform) {
            memory.last_good.insert(entity, transform.translation);
            continue;
        }
        if memory.reported.insert(entity) {
            let name = name.map_or_else(|| format!("{entity}"), |n| format!("{n} ({entity})"));
            error!(
                "broken transform on {name}: {:?}; restoring its last valid position",
                *transform
            );
        }
        let last = memory.last_good.get(&entity).copied().unwrap_or(Vec3::ZERO);
        *transform = Transform {
            translation: last,
            rotation: if transform.rotation.is_finite() {
                transform.rotation.normalize()
            } else {
                Quat::IDENTITY
            },
            scale: if transform.scale.is_finite() {
                transform.scale
            } else {
                Vec3::ONE
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_transforms_are_restored() {
        let mut app = App::new();
        app.add_systems(Update, repair_broken_transforms);
        let entity = app
            .world_mut()
            .spawn(Transform::from_xyz(1.0, 2.0, 3.0))
            .id();
        app.update();

        app.world_mut()
            .get_mut::<Transform>(entity)
            .unwrap()
            .translation = Vec3::splat(f32::NAN);
        app.update();
        assert_eq!(
            app.world().get::<Transform>(entity).unwrap().translation,
            Vec3::new(1.0, 2.0, 3.0)
        );

        app.world_mut()
            .get_mut::<Transform>(entity)
            .unwrap()
            .translation = Vec3::splat(1e9);
        app.update();
        assert_eq!(
            app.world().get::<Transform>(entity).unwrap().translation,
            Vec3::new(1.0, 2.0, 3.0)
        );
    }
}
