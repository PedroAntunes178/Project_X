//! The "ears" for 3D sound.
//!
//! Bevy hears spatial sounds from the entity with a `SpatialListener` component: it has a left
//! and a right ear (offsets along its local X axis), and each ear hears a sound louder the
//! closer it is. There must be only one listener.
//!
//! The camera of this game hovers far above the player, so ears on the camera would hear
//! everything as distant. Instead the listener stands **where the players are** (their average
//! position in co-op) and **turns with the camera**: a monster on the left of the screen is
//! heard in the left ear.

use bevy::prelude::*;

use crate::core::components::{Dead, Player};

/// Distance between the ears, in metres. Wider = sounds pan left/right more strongly.
pub const EAR_GAP: f32 = 4.0;
/// The ears are this high above the players' feet (roughly head height).
pub const EAR_HEIGHT: f32 = 1.5;

/// Marks the one listener entity this module spawns.
#[derive(Component)]
pub struct AudioListener;

pub fn spawn_listener(mut commands: Commands) {
    commands.spawn((
        Name::new("Audio listener"),
        AudioListener,
        SpatialListener::new(EAR_GAP),
        Transform::default(),
    ));
}

/// Where the ears should be: the average of the living players' positions (or of all players
/// if everyone is dead, so the death sound is still heard from the right place).
pub fn listener_position(living: &[Vec3], all: &[Vec3]) -> Option<Vec3> {
    let positions = if living.is_empty() { all } else { living };
    if positions.is_empty() {
        return None;
    }
    let mean = positions.iter().copied().sum::<Vec3>() / positions.len() as f32;
    mean.is_finite().then_some(mean + Vec3::Y * EAR_HEIGHT)
}

/// Keeps the listener on the players and turned like the camera. Without players (menus), it
/// stays where the camera is; without either, it stays put.
pub fn follow_players(
    players: Query<(&GlobalTransform, Has<Dead>), With<Player>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut listener: Query<&mut Transform, With<AudioListener>>,
) {
    let Ok(mut ears) = listener.single_mut() else {
        return;
    };
    let all: Vec<Vec3> = players.iter().map(|(t, _)| t.translation()).collect();
    let living: Vec<Vec3> = players
        .iter()
        .filter(|(_, dead)| !dead)
        .map(|(t, _)| t.translation())
        .collect();
    let camera = cameras.iter().next();
    if let Some(position) = listener_position(&living, &all) {
        ears.translation = position;
    } else if let Some(camera) = camera {
        ears.translation = camera.translation();
    }
    if let Some(camera) = camera {
        // Only the camera's turn around the vertical axis matters for left/right; dropping
        // its downward tilt keeps both ears at the same height.
        let (yaw, _, _) = camera.rotation().to_euler(EulerRot::YXZ);
        if yaw.is_finite() {
            ears.rotation = Quat::from_rotation_y(yaw);
        }
    }
}
