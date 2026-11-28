//! Fires that flicker: any model part named `Flame` (the campfire's fire) gets a warm point light
//! in the palette's `light` colour, and both the flame and the light flicker.
//!
//! This is purely cosmetic, so it uses its own wobble (sums of sines with a per-flame offset),
//! never `RunRng`.

use bevy::prelude::*;

use super::palette::ModelPalette;

/// The name of the part that flickers (see `tools/blender/world_objects.py`).
pub const FLAME_PART: &str = "Flame";
/// How bright the fire's light is on average (lumens) and how far it reaches (meters).
const FLAME_LIGHT_INTENSITY: f32 = 40_000.0;
const FLAME_LIGHT_RANGE: f32 = 7.0;
/// The light sits this high above the flame's origin (meters), in the middle of the fire.
const FLAME_LIGHT_HEIGHT: f32 = 0.35;

/// A flame part, with its rest transform and its own offset in the wobble.
#[derive(Component, Debug, Clone)]
pub struct Flicker {
    rest: Transform,
    phase: f32,
    light: Entity,
}

/// The point light a flame adds.
#[derive(Component, Debug, Clone, Copy)]
pub struct FlameLight;

/// How lively the fire is at time `t` for a flame with `phase`: about 1.0, between 0.75 and
/// 1.25. Three sines at unrelated speeds never repeat visibly.
pub fn flicker(t: f32, phase: f32) -> f32 {
    let wobble = 0.5 * (t * 7.3 + phase).sin()
        + 0.3 * (t * 13.1 + phase * 2.3).sin()
        + 0.2 * (t * 23.7 + phase * 0.7).sin();
    1.0 + 0.25 * wobble
}

/// Finds newly spawned `Flame` parts and gives each one a light.
pub(super) fn light_new_flames(
    mut commands: Commands,
    flames: Query<(Entity, &Name, &Transform), Added<Name>>,
    palette: Res<ModelPalette>,
) {
    for (entity, name, transform) in &flames {
        if name.as_str() != FLAME_PART {
            continue;
        }
        // A phase per flame, so neighbouring fires don't flicker in step.
        let phase = (entity.to_bits() % 997) as f32 * 0.37;
        let light = commands
            .spawn((
                FlameLight,
                PointLight {
                    color: palette.0.light,
                    intensity: FLAME_LIGHT_INTENSITY,
                    range: FLAME_LIGHT_RANGE,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, FLAME_LIGHT_HEIGHT, 0.0),
                ChildOf(entity),
            ))
            .id();
        commands.entity(entity).insert(Flicker {
            rest: *transform,
            phase,
            light,
        });
    }
}

/// Makes every flame dance (taller and thinner, then shorter and wider) and its light pulse.
pub(super) fn flicker_flames(
    time: Res<Time>,
    palette: Res<ModelPalette>,
    mut flames: Query<(&Flicker, &mut Transform), Without<FlameLight>>,
    mut lights: Query<&mut PointLight, With<FlameLight>>,
) {
    let t = time.elapsed_secs();
    for (flicker_state, mut transform) in &mut flames {
        let k = flicker(t, flicker_state.phase);
        let wide = 1.0 / k.sqrt();
        transform.scale = flicker_state.rest.scale * Vec3::new(wide, k, wide);
        if let Ok(mut light) = lights.get_mut(flicker_state.light) {
            light.intensity = FLAME_LIGHT_INTENSITY * k * k;
            light.color = palette.0.light;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flicker_stays_in_a_gentle_range() {
        for i in 0..2000 {
            let k = flicker(i as f32 * 0.013, 1.7);
            assert!((0.74..=1.26).contains(&k), "{k}");
        }
    }
}
