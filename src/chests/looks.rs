//! How items lying on the ground look, so they read as "loot" and not as part of the floor.
//!
//! In the first playtest a dropped Iron Mail was a grey cube that looked like a rock (bug 6).
//! Now every item on the ground (chest loot, keys, and the inventory's dropped items):
//! - shows its own model when it has a real one (`ModelDef::gltf`), a loot bag otherwise (keys
//!   keep their own model: a gold or iron key is easy to tell apart);
//! - has a small marker floating above it that bobs and spins ([`GroundLootMarker`]);
//! - shows its name when the mouse is over it (the UI reads its `Name`).
//!
//! The chests module owns these looks; the inventory module uses them for dropped items
//! through `chests::api`.

use bevy::prelude::*;

use crate::content::loot::{LOOT_BAG_MODEL, LOOT_MARKER_MODEL};
use crate::core::components::Model;
use crate::core::ids::ModelId;
use crate::core::items::{ItemDef, ItemKind};
use crate::core::models::ModelDef;
use crate::core::registry::Registry;

/// How high the marker floats above the item's feet (meters).
const MARKER_HEIGHT: f32 = 0.9;
/// How far it bobs up and down (meters) and how fast (radians per second).
const MARKER_BOB: f32 = 0.08;
const MARKER_BOB_SPEED: f32 = 3.0;
/// How fast it spins (radians per second).
const MARKER_SPIN_SPEED: f32 = 1.5;

/// The model an item shows while it lies on the ground: its own model if it has a real one (or
/// it's a key), a loot bag otherwise. A placeholder model is often a plain box or ball, which
/// on the ground looks like a rock.
pub fn ground_model(def: &ItemDef, models: &Registry<ModelDef>) -> ModelId {
    let real_model = models.get(def.model).is_some_and(|m| m.gltf.is_some());
    if real_model || matches!(def.kind, ItemKind::Key(_)) {
        def.model
    } else {
        LOOT_BAG_MODEL
    }
}

/// The little marker floating above an item on the ground. Spawn it as a child of the item:
/// `commands.spawn((..., children![ground_marker()]))`. It is purely cosmetic.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct GroundLootMarker {
    /// Seconds since it appeared (drives the bob and the spin).
    age: f32,
}

/// The marker's components, ready to spawn as a child of an item lying on the ground.
pub fn ground_marker() -> impl Bundle {
    (
        Name::new("Loot marker"),
        GroundLootMarker::default(),
        Model(LOOT_MARKER_MODEL),
        // Upside down, so the cone points at the item.
        Transform::from_xyz(0.0, MARKER_HEIGHT, 0.0)
            .with_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
    )
}

/// Where the marker is `age` seconds after it appeared: a gentle bob, a slow spin (still
/// pointing down). Pure, so it can be tested.
pub fn marker_transform(age: f32) -> Transform {
    let bob = (age * MARKER_BOB_SPEED).sin() * MARKER_BOB;
    let spin = Quat::from_rotation_y(age * MARKER_SPIN_SPEED);
    Transform::from_xyz(0.0, MARKER_HEIGHT + bob, 0.0)
        .with_rotation(spin * Quat::from_rotation_x(std::f32::consts::PI))
}

/// Bobs and spins every loot marker. A visual, so it runs in `Update` (it also keeps moving
/// while a window freezes the game, which is fine for a decoration).
pub(super) fn animate_ground_markers(
    time: Res<Time>,
    mut markers: Query<(&mut GroundLootMarker, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut marker, mut transform) in &mut markers {
        marker.age += dt;
        *transform = marker_transform(marker.age);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_floats_above_the_item_and_stays_finite() {
        for age in [0.0, 0.5, 10.0, 1000.0] {
            let t = marker_transform(age);
            assert!(t.translation.is_finite() && t.rotation.is_finite());
            assert!(t.translation.y > MARKER_HEIGHT - MARKER_BOB - 1e-4);
            assert!(t.translation.y < MARKER_HEIGHT + MARKER_BOB + 1e-4);
            // Still pointing down.
            assert!((t.rotation * Vec3::Y).y < -0.99);
        }
    }
}
