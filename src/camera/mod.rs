//! Isometric camera that follows the player.
//!
//! The camera looks down at a fixed angle (no rotation) and follows the player smoothly (in
//! local co-op: the centre of the living players).
//! The scroll wheel zooms in and out within limits. With a controller, the camera looks a
//! little ahead of where the player walks ([`CameraTuning::look_ahead`]).
//!
//! ## Smoothing
//! Both the follow and the zoom use `core::motion::SecondOrder`: a small spring-like equation
//! tuned by three numbers (f, ζ, r; see `core/motion.rs`). They start from
//! `MotionParams::SMOOTH` and can be tweaked live through the [`CameraTuning`] resource.
//! When the followed player is teleported (spawn, new floor, Returning Feather) the camera
//! `reset`s and jumps instead of gliding across the map.
//!
//! Everything here is visual, so it runs in `Update` (every frame) and never moves gameplay
//! entities.

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;

use crate::core::components::{Dead, Player, Velocity};
use crate::core::input::{InputDevice, LastInput};
use crate::core::messages::Teleported;
use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::states::{AppState, PauseState};

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraTuning>()
            .register_type::<CameraTuning>()
            .add_systems(OnEnter(AppState::InRun), spawn_camera_and_light)
            .add_systems(
                Update,
                (
                    zoom_with_scroll_wheel.run_if(in_state(PauseState::Running)),
                    follow_player,
                )
                    .chain()
                    .run_if(in_state(AppState::InRun)),
            );
    }
}

/// Marks the game camera.
#[derive(Component, Debug, Default)]
pub struct PlayerCamera;

/// Camera settings. A resource, so they can be tweaked while the game runs (for example with
/// an inspector) and the change shows up straight away.
#[derive(Resource, Debug, Clone, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct CameraTuning {
    /// How the camera follows the player.
    pub follow: MotionParams,
    /// How the zoom eases to the scrolled distance.
    pub zoom: MotionParams,
    /// Turn around the vertical axis (radians). 45° looks along the grid's diagonal, the
    /// classic isometric view.
    pub yaw: f32,
    /// How far the camera looks down (radians from horizontal).
    pub pitch: f32,
    /// Vertical field of view (radians). Narrow, so the view is close to a true isometric one
    /// while keeping a little depth.
    pub fov: f32,
    /// Distance from the player, in meters (zoom), and its limits.
    pub default_distance: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    /// Each scroll-wheel notch changes the distance by this fraction.
    pub zoom_per_notch: f32,
    /// The camera looks at this point above the player's feet (meters).
    pub look_height: f32,
    /// While playing with a controller, the camera looks this far (meters) ahead of the player
    /// in the direction they walk, so you see more of where you're going. The mouse already
    /// points where you go, so it gets no look-ahead.
    pub look_ahead: f32,
}

impl Default for CameraTuning {
    fn default() -> Self {
        Self {
            follow: MotionParams::SMOOTH,
            zoom: MotionParams::SMOOTH,
            yaw: FRAC_PI_4,
            pitch: 50f32.to_radians(),
            fov: 30f32.to_radians(),
            default_distance: 34.0,
            min_distance: 14.0,
            max_distance: 60.0,
            zoom_per_notch: 0.12,
            look_height: 1.0,
            look_ahead: 2.0,
        }
    }
}

impl CameraTuning {
    /// The camera's (fixed) rotation.
    pub fn rotation(&self) -> Quat {
        // Yaw around Y, then pitch down around the camera's own X axis.
        Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0)
    }

    /// Where the camera stands to look at `focus` from `distance` meters away.
    /// The camera looks along its local -Z, so it sits `distance` along its local +Z.
    pub fn eye(&self, focus: Vec3, distance: f32) -> Vec3 {
        focus + self.rotation() * Vec3::Z * distance
    }

    /// Clamps a zoom distance to the limits (and replaces garbage with the default).
    pub fn clamp_distance(&self, distance: f32) -> f32 {
        if distance.is_finite() {
            distance.clamp(self.min_distance, self.max_distance)
        } else {
            self.default_distance
        }
    }
}

/// The camera's smoothed state.
#[derive(Component, Debug, Clone)]
pub struct CameraRig {
    /// The point the camera looks at, following the player.
    focus: SecondOrder<Vec3>,
    /// The distance from the focus, following `target_distance`.
    distance: SecondOrder<f32>,
    /// The distance the scroll wheel asked for.
    target_distance: f32,
    /// The player being followed. When it changes, the camera jumps to the new one.
    following: Option<Entity>,
}

/// A target that moves farther than this in one frame is a teleport, even if nobody sent
/// `Teleported` (a safety net; see `SecondOrder::with_snap_distance`).
const SNAP_DISTANCE: f32 = 30.0;

impl CameraRig {
    fn new(tuning: &CameraTuning, focus: Vec3) -> Self {
        Self {
            focus: SecondOrder::new(tuning.follow, focus).with_snap_distance(SNAP_DISTANCE),
            distance: SecondOrder::new(tuning.zoom, tuning.default_distance),
            target_distance: tuning.default_distance,
            following: None,
        }
    }

    /// Rebuilds the springs with new parameters, keeping where the camera is now.
    fn retune(&mut self, tuning: &CameraTuning) {
        self.focus =
            SecondOrder::new(tuning.follow, self.focus.value()).with_snap_distance(SNAP_DISTANCE);
        self.distance = SecondOrder::new(tuning.zoom, self.distance.value());
    }
}

/// The camera and the sun, for the duration of a run.
fn spawn_camera_and_light(mut commands: Commands, tuning: Res<CameraTuning>) {
    let rig = CameraRig::new(&tuning, Vec3::ZERO);
    let eye = tuning.eye(Vec3::ZERO, tuning.default_distance);
    commands.spawn((
        Name::new("Player camera"),
        PlayerCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: tuning.fov,
            ..default()
        }),
        Transform::from_translation(eye).with_rotation(tuning.rotation()),
        rig,
        DespawnOnExit(AppState::InRun),
    ));

    // A sun from high up and to the side, so cliffs and walls get a lit and a shaded face.
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, PI * 0.15, -PI * 0.3, 0.0)),
        // Shadows only as far as the camera can see at full zoom-out: sharper shadows.
        CascadeShadowConfigBuilder {
            maximum_distance: 90.0,
            ..default()
        }
        .build(),
        DespawnOnExit(AppState::InRun),
    ));
}

/// Scroll wheel → target zoom distance. Scrolling up zooms in.
fn zoom_with_scroll_wheel(
    scroll: Res<AccumulatedMouseScroll>,
    tuning: Res<CameraTuning>,
    mut rigs: Query<&mut CameraRig>,
) {
    // Mouse wheels scroll in "lines" (notches); touchpads in pixels.
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if notches == 0.0 || !notches.is_finite() {
        return;
    }
    for mut rig in &mut rigs {
        // Multiplying (rather than adding) makes each notch feel the same near and far.
        let factor = (1.0 - tuning.zoom_per_notch).powf(notches);
        rig.target_distance = tuning.clamp_distance(rig.target_distance * factor);
    }
}

/// The look-ahead offset for a player walking at `velocity` (meters per second): up to
/// `distance` meters in the walking direction, growing with speed up to 4 m/s.
pub fn look_ahead(velocity: Vec3, distance: f32) -> Vec3 {
    let ground = Vec3::new(velocity.x, 0.0, velocity.z);
    let speed = ground.length();
    if !speed.is_finite() || speed < 0.1 {
        return Vec3::ZERO;
    }
    ground / speed * distance * (speed / 4.0).min(1.0)
}

/// Moves the camera after the players, smoothly: the first player in single-player, the
/// centre of the living players in local co-op (task 33; task 34 splits the screen when they
/// are far apart).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn follow_player(
    time: Res<Time>,
    tuning: Res<CameraTuning>,
    last_input: Option<Res<LastInput>>,
    mut teleports: MessageReader<Teleported>,
    players: Query<
        (Entity, &Transform, Option<&Velocity>, Has<Dead>),
        (With<Player>, Without<CameraRig>),
    >,
    mut cameras: Query<(&mut Transform, &mut CameraRig, &mut Projection)>,
) {
    // `Time` in `Update` is virtual time: it stops while the game is paused or frozen, and so
    // does the camera (like every other animation).
    let dt = time.delta_secs();
    let teleported: Vec<Entity> = teleports.read().map(|t| t.entity).collect();
    // "First" player = lowest entity id, so it doesn't change from frame to frame.
    let followed = players.iter().min_by_key(|(entity, ..)| *entity);
    let pad = last_input.is_some_and(|last| last.device == InputDevice::Gamepad);
    // Co-op: the centre of the living players (of everyone, if nobody is alive).
    let living: Vec<Vec3> = players
        .iter()
        .filter(|(.., dead)| !dead)
        .map(|(_, transform, ..)| transform.translation)
        .collect();
    let coop = players.iter().count() > 1;
    let centre = if living.is_empty() {
        players.iter().map(|(_, t, ..)| t.translation).sum::<Vec3>()
            / players.iter().count().max(1) as f32
    } else {
        living.iter().sum::<Vec3>() / living.len() as f32
    };
    let any_teleported = players.iter().any(|(e, ..)| teleported.contains(&e));

    for (mut transform, mut rig, mut projection) in &mut cameras {
        // Someone tweaked the tuning (e.g. in an inspector): apply the new f, ζ, r.
        if tuning.is_changed() && !tuning.is_added() {
            rig.retune(&tuning);
        }
        if let Some((player, player_transform, velocity, _)) = followed {
            let ahead = match velocity {
                Some(velocity) if pad && !coop => look_ahead(velocity.0, tuning.look_ahead),
                _ => Vec3::ZERO,
            };
            let at = if coop {
                centre
            } else {
                player_transform.translation
            };
            let target = at + Vec3::Y * tuning.look_height + ahead;
            if rig.following != Some(player) || any_teleported {
                rig.focus.reset(target);
                rig.following = Some(player);
            } else {
                rig.focus.update(dt, target);
            }
        }
        let target_distance = tuning.clamp_distance(rig.target_distance);
        let distance = tuning.clamp_distance(rig.distance.update(dt, target_distance));

        transform.rotation = tuning.rotation();
        transform.translation = tuning.eye(rig.focus.value(), distance);
        if let Projection::Perspective(perspective) = projection.as_mut()
            && perspective.fov != tuning.fov
        {
            perspective.fov = tuning.fov;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_looks_at_its_focus() {
        let tuning = CameraTuning::default();
        let focus = Vec3::new(3.0, 1.0, -2.0);
        let eye = tuning.eye(focus, 20.0);
        assert!((eye.distance(focus) - 20.0).abs() < 1e-3);
        assert!(eye.y > focus.y, "the camera is above what it looks at");
        // Looking along the camera's forward from the eye passes through the focus.
        let forward = tuning.rotation() * Vec3::NEG_Z;
        assert!((eye + forward * 20.0).distance(focus) < 1e-3);
    }

    #[test]
    fn the_camera_looks_ahead_where_you_walk() {
        assert_eq!(look_ahead(Vec3::ZERO, 2.0), Vec3::ZERO);
        assert_eq!(look_ahead(Vec3::NAN, 2.0), Vec3::ZERO);
        let fast = look_ahead(Vec3::new(8.0, 3.0, 0.0), 2.0);
        assert!((fast - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5);
        let slow = look_ahead(Vec3::new(0.0, 0.0, 2.0), 2.0);
        assert!((slow - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-5);
    }

    #[test]
    fn zoom_stays_within_limits() {
        let tuning = CameraTuning::default();
        assert_eq!(tuning.clamp_distance(1.0), tuning.min_distance);
        assert_eq!(tuning.clamp_distance(1000.0), tuning.max_distance);
        assert_eq!(tuning.clamp_distance(f32::NAN), tuning.default_distance);
    }
}
