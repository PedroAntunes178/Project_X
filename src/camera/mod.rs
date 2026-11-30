//! Isometric camera that follows the players, with a dynamic split-screen in local co-op.
//!
//! The camera looks down at a fixed angle (no rotation) and follows the player smoothly.
//! The scroll wheel zooms in and out within limits. With a controller, the camera looks a
//! little ahead of where the player walks ([`CameraTuning::look_ahead`]).
//!
//! ## Co-op: one view while close, split when apart
//! Every player has their own game camera ([`PlayerCamera`] with [`api::ViewOf`]). While the
//! players are close, all cameras look at the middle of the players still standing, zooming out
//! a little to keep everyone on screen; only the first camera renders then. When the zoom-out
//! reaches its limit, the screen is cut between the players (or groups of players) that no
//! longer fit together: a turning line for two, wedges or strips for three or four (see
//! `split.rs` for the geometry, `composite.rs` for how the pictures are put together).
//!
//! ## Smoothing
//! Each player's look-at point and the zoom use `core::motion::SecondOrder`: a small spring-like
//! equation tuned by three numbers (f, ζ, r; see `core/motion.rs`). They start from
//! `MotionParams::SMOOTH` and can be tweaked live through the [`CameraTuning`] resource.
//! The cameras are placed straight from those smoothed points, so while the players are close
//! all cameras are exactly the same and the split can start without a jump.
//! When a player is teleported (spawn, new floor, Returning Feather) their point `reset`s and
//! the camera jumps instead of gliding across the map.
//!
//! Everything here is visual, so it runs in `Update` (every frame) and never moves gameplay
//! entities.

pub mod api;
mod composite;
mod split;

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::camera::visibility::VisibilitySystems;
use bevy::camera::{CameraUpdateSystems, SubCameraView, Viewport};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::CascadeShadowConfigBuilder;
use bevy::light::SimulationLightSystems;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::core::components::{Dead, Player, Velocity};
use crate::core::input::{InputDevice, LastInput};
use crate::core::messages::Teleported;
use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::party::PlayerSlot;
use crate::core::states::{AppState, PauseState};

use api::{CursorCamera, ViewOf};
use composite::{
    CompositeAvailable, CompositeNode, SplitScreenMaterial, ViewImage, image_target, target_image,
    window_size,
};

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        composite::add_composite(app);
        app.init_resource::<CameraTuning>()
            .register_type::<CameraTuning>()
            .add_systems(
                OnEnter(AppState::InRun),
                (reset_follow, spawn_light, composite::spawn_composite),
            )
            .add_systems(
                Update,
                (
                    sync_cameras,
                    composite::resize_view_images,
                    zoom_with_scroll_wheel.run_if(in_state(PauseState::Running)),
                    follow_players,
                )
                    .chain()
                    .run_if(in_state(AppState::InRun)),
            )
            // After Bevy sizes the projections to the viewports, before it works out what each
            // camera sees and where the sun's shadows go.
            .add_systems(
                PostUpdate,
                keep_full_view_aspect
                    .after(CameraUpdateSystems)
                    .before(VisibilitySystems::UpdateFrusta)
                    .before(SimulationLightSystems::UpdateDirectionalLightCascades),
            );
    }
}

/// Marks the game cameras (one per player).
#[derive(Component, Debug, Default)]
pub struct PlayerCamera;

/// Which view a game camera is: 0 for Player 1's (the one that renders the shared view).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct ViewIndex(usize);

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
    /// Co-op: how much farther than the scrolled zoom the shared view may zoom out to keep
    /// everyone on screen (1.2 = 20% farther) before the screen splits.
    pub shared_zoom_out: f32,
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
            shared_zoom_out: 1.2,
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

    /// The distance the shared view uses: the scrolled one (`scrolled`), or farther if a player at
    /// `fit` meters would otherwise leave the "keep" area, but never more than
    /// `shared_zoom_out` × the scrolled one.
    pub fn shared_distance(&self, scrolled: f32, fit: f32) -> f32 {
        let scrolled = self.clamp_distance(scrolled);
        let limit = scrolled * self.shared_zoom_out.max(1.0);
        if fit.is_finite() {
            fit.clamp(scrolled, limit)
        } else {
            scrolled
        }
    }
}

/// The cameras' smoothed state, shared by all game cameras.
#[derive(Resource, Debug, Clone)]
struct CameraFollow {
    /// Each player's smoothed look-at point.
    tracks: Vec<(Entity, SecondOrder<Vec3>)>,
    /// The distance from the focus, following the scrolled (and, in co-op, fitted) distance.
    distance: SecondOrder<f32>,
    /// The distance the scroll wheel asked for.
    target_distance: f32,
}

/// A target that moves farther than this in one frame is a teleport, even if nobody sent
/// `Teleported` (a safety net; see `SecondOrder::with_snap_distance`).
const SNAP_DISTANCE: f32 = 30.0;

impl CameraFollow {
    fn new(tuning: &CameraTuning) -> Self {
        Self {
            tracks: Vec::new(),
            distance: SecondOrder::new(tuning.zoom, tuning.default_distance),
            target_distance: tuning.default_distance,
        }
    }

    fn track(tuning: &CameraTuning, at: Vec3) -> SecondOrder<Vec3> {
        SecondOrder::new(tuning.follow, at).with_snap_distance(SNAP_DISTANCE)
    }

    /// Rebuilds the springs with new parameters, keeping where the cameras are now.
    fn retune(&mut self, tuning: &CameraTuning) {
        for (_, track) in &mut self.tracks {
            *track = Self::track(tuning, track.value());
        }
        self.distance = SecondOrder::new(tuning.zoom, self.distance.value());
    }
}

impl FromWorld for CameraFollow {
    fn from_world(world: &mut World) -> Self {
        let tuning = world
            .get_resource::<CameraTuning>()
            .cloned()
            .unwrap_or_default();
        Self::new(&tuning)
    }
}

/// A fresh camera state for every run.
fn reset_follow(mut commands: Commands, tuning: Res<CameraTuning>) {
    commands.insert_resource(CameraFollow::new(&tuning));
}

/// The sun, for the duration of a run.
fn spawn_light(mut commands: Commands) {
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

/// The players in a stable order: by slot (Player 1 first), then by entity.
fn players_in_order<'a>(
    players: impl Iterator<Item = (Entity, Option<&'a PlayerSlot>)>,
) -> Vec<Entity> {
    let mut players: Vec<(u8, Entity)> = players
        .map(|(entity, slot)| (slot.map_or(u8::MAX, |s| s.0), entity))
        .collect();
    players.sort();
    players.into_iter().map(|(_, entity)| entity).collect()
}

/// Keeps one game camera per player (at least one, so the world shows before the players
/// spawn): spawns the missing ones, despawns the extra ones, and tells each which player it
/// follows.
#[allow(clippy::too_many_arguments)]
fn sync_cameras(
    mut commands: Commands,
    tuning: Res<CameraTuning>,
    available: Option<Res<CompositeAvailable>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: Option<ResMut<Assets<Image>>>,
    players: Query<(Entity, Option<&PlayerSlot>), With<Player>>,
    mut cameras: Query<(Entity, &ViewIndex, &mut ViewOf)>,
) {
    let order = players_in_order(players.iter());
    let wanted: Vec<Option<Entity>> = if order.is_empty() {
        vec![None]
    } else {
        order.into_iter().map(Some).collect()
    };
    let mut have = vec![false; wanted.len()];
    for (entity, index, mut view_of) in &mut cameras {
        match wanted.get(index.0) {
            Some(player) => {
                have[index.0] = true;
                if view_of.0 != *player {
                    view_of.0 = *player;
                }
            }
            None => commands.entity(entity).despawn(),
        }
    }
    let (size, scale_factor) = window_size(windows.single().ok());
    for (index, player) in wanted.into_iter().enumerate() {
        if have[index] {
            continue;
        }
        let mut camera = commands.spawn((
            Name::new(format!("Player camera {}", index + 1)),
            PlayerCamera,
            ViewIndex(index),
            ViewOf(player),
            Camera3d::default(),
            Camera {
                // Drawn before the split-screen camera, which shows the pictures.
                order: index as isize - 10,
                // Only the first camera renders until the screen splits.
                is_active: index == 0,
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                fov: tuning.fov,
                ..default()
            }),
            Transform::from_translation(tuning.eye(Vec3::ZERO, tuning.default_distance))
                .with_rotation(tuning.rotation()),
            DespawnOnExit(AppState::InRun),
        ));
        if index == 0 {
            camera.insert(CursorCamera);
        }
        // With a renderer, draw into an image the split-screen material combines.
        if let (Some(_), Some(images)) = (available.as_ref(), images.as_mut()) {
            let image = images.add(target_image(size));
            camera.insert((image_target(&image, scale_factor), ViewImage(image)));
        }
    }
}

/// A camera that draws only part of the screen (`viewport`) shows that part of its full view
/// (`sub_camera_view`). Bevy sizes the projection to the viewport, though: its aspect ratio
/// becomes the part's, and the frustum it culls with (and the shadow cascades) then cover a
/// *centred* view of that shape, not the off-centre part actually shown, so things near that
/// part's edge vanish (only their shadows were left). Keeping the projection at the full
/// screen's aspect makes Bevy's frustum the whole view, which contains the part shown.
/// (What is drawn doesn't change: the sub view uses the full size either way.)
fn keep_full_view_aspect(mut cameras: Query<(&Camera, &mut Projection), With<PlayerCamera>>) {
    for (camera, mut projection) in &mut cameras {
        let Some(sub_view) = camera.sub_camera_view else {
            continue;
        };
        let full = sub_view.full_size.as_vec2();
        if full.y <= 0.0 {
            continue;
        }
        let aspect = full.x / full.y;
        // Read first, write only on a change (writing marks the projection changed).
        if let Projection::Perspective(perspective) = projection.as_ref()
            && (perspective.aspect_ratio - aspect).abs() > 1e-4
            && let Projection::Perspective(perspective) = projection.as_mut()
        {
            perspective.aspect_ratio = aspect;
        }
    }
}

/// Scroll wheel → target zoom distance. Scrolling up zooms in.
fn zoom_with_scroll_wheel(
    scroll: Res<AccumulatedMouseScroll>,
    tuning: Res<CameraTuning>,
    mut follow: ResMut<CameraFollow>,
) {
    // Mouse wheels scroll in "lines" (notches); touchpads in pixels.
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if notches == 0.0 || !notches.is_finite() {
        return;
    }
    // Multiplying (rather than adding) makes each notch feel the same near and far.
    let factor = (1.0 - tuning.zoom_per_notch).powf(notches);
    follow.target_distance = tuning.clamp_distance(follow.target_distance * factor);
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

/// The shared view: the centre of `living`, the distance that keeps them all on screen (within
/// the zoom-out limit), and the distance that would really be needed (`fit`, no limit).
fn shared_framing(
    tuning: &CameraTuning,
    living: &[Vec3],
    scrolled: f32,
    aspect: f32,
) -> (Vec3, f32, f32) {
    if living.is_empty() {
        return (Vec3::ZERO, tuning.clamp_distance(scrolled), 0.0);
    }
    let centre = living.iter().sum::<Vec3>() / living.len() as f32;
    let fit = living
        .iter()
        .map(|p| {
            split::fit_distance(
                split::screen_offset(tuning.rotation(), *p - centre),
                aspect,
                tuning.fov,
            )
        })
        .fold(0.0, f32::max);
    (centre, tuning.shared_distance(scrolled, fit), fit)
}

/// Moves the cameras after the players, smoothly, splits and merges the screen, and tells the
/// mouse (the [`CursorCamera`]) about it.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn follow_players(
    mut commands: Commands,
    time: Res<Time>,
    tuning: Res<CameraTuning>,
    last_input: Option<Res<LastInput>>,
    mut follow: ResMut<CameraFollow>,
    mut teleports: MessageReader<Teleported>,
    windows: Query<&Window, With<PrimaryWindow>>,
    players: Query<
        (
            Entity,
            &Transform,
            Option<&Velocity>,
            Option<&PlayerSlot>,
            Has<Dead>,
        ),
        (With<Player>, Without<PlayerCamera>),
    >,
    mut cameras: Query<
        (
            Entity,
            &ViewIndex,
            &mut Transform,
            &mut Camera,
            &mut Projection,
            Option<&ViewImage>,
            Has<CursorCamera>,
        ),
        With<PlayerCamera>,
    >,
    nodes: Query<&MaterialNode<SplitScreenMaterial>, With<CompositeNode>>,
    mut materials: Option<ResMut<Assets<SplitScreenMaterial>>>,
) {
    // `Time` in `Update` is virtual time: it stops while the game is paused or frozen, and so
    // do the cameras (like every other animation).
    let dt = time.delta_secs();
    let teleported: Vec<Entity> = teleports.read().map(|t| t.entity).collect();
    // Someone tweaked the tuning (e.g. in an inspector): apply the new f, ζ, r.
    if tuning.is_changed() && !tuning.is_added() {
        follow.retune(&tuning);
    }

    // 1. Each player's smoothed look-at point.
    let order = players_in_order(players.iter().map(|(e, _, _, slot, _)| (e, slot)));
    let solo = order.len() == 1;
    let pad = last_input.is_some_and(|last| last.device == InputDevice::Gamepad);
    follow.tracks.retain(|(entity, _)| order.contains(entity));
    for &player in &order {
        let Ok((_, transform, velocity, _, _)) = players.get(player) else {
            continue;
        };
        let ahead = match velocity {
            Some(velocity) if pad && solo => look_ahead(velocity.0, tuning.look_ahead),
            _ => Vec3::ZERO,
        };
        let target = transform.translation + Vec3::Y * tuning.look_height + ahead;
        match follow.tracks.iter_mut().find(|(e, _)| *e == player) {
            Some((_, track)) if !teleported.contains(&player) => {
                track.update(dt, target);
            }
            Some((_, track)) => track.reset(target),
            None => follow
                .tracks
                .push((player, CameraFollow::track(&tuning, target))),
        }
    }
    let points: Vec<(Entity, Vec3)> = follow
        .tracks
        .iter()
        .map(|(entity, track)| (*entity, track.value()))
        .collect();
    let point = |player: Entity| points.iter().find(|(e, _)| *e == player).map(|(_, p)| *p);
    // The players still standing (everyone, if nobody is).
    let standing: Vec<Entity> = order
        .iter()
        .copied()
        .filter(|p| !players.get(*p).is_ok_and(|(.., dead)| dead))
        .collect();
    let followed = if standing.is_empty() {
        &order
    } else {
        &standing
    };
    let living: Vec<Vec3> = followed.iter().filter_map(|p| point(*p)).collect();

    // 2. Zoom: the scrolled distance, or a little farther to keep everyone on screen.
    let window = windows.single().ok();
    let aspect = window.map_or(16.0 / 9.0, |w| {
        let size = w.size();
        if size.y > 0.0 {
            size.x / size.y
        } else {
            16.0 / 9.0
        }
    });
    let (centre, wanted, _) = shared_framing(&tuning, &living, follow.target_distance, aspect);
    let snap = order.iter().any(|p| teleported.contains(p));
    let distance = if snap {
        follow.distance.reset(wanted);
        wanted
    } else {
        follow.distance.update(dt, wanted)
    };
    let distance = if distance.is_finite() {
        distance
    } else {
        wanted
    };

    // 3. How the screen is shared: one picture per group of standing players that fit together.
    let views = split::voronoi_views(&living, tuning.rotation(), distance, aspect, tuning.fov);
    // Camera index (player order) of each standing player, and of the camera that renders each
    // picture (its first player's).
    let camera_of: Vec<usize> = followed
        .iter()
        .filter(|p| point(**p).is_some())
        .filter_map(|p| order.iter().position(|o| o == p))
        .collect();
    let pictures = views.pictures();
    let renderer: Vec<usize> = (0..pictures)
        .filter_map(|g| views.group.iter().position(|x| *x == g))
        .filter_map(|site| camera_of.get(site).copied())
        .collect();

    // 4. Place the cameras. Each renderer draws only the part of the screen its picture covers
    // (`viewport`), as that part of its full view (`sub_camera_view`), so the split costs about
    // one screen's worth of pixels.
    let (image_size, _) = window_size(window);
    let full = image_size.as_vec2();
    let cursor_site = match (window.and_then(Window::cursor_position), window) {
        (Some(cursor), Some(window)) if window.height() > 0.0 => {
            let at = (cursor - window.size() * 0.5) / (window.height() * 0.5);
            views.cell_at(at)
        }
        _ => 0,
    };
    let cursor_index = views
        .group
        .get(cursor_site)
        .and_then(|g| renderer.get(*g))
        .copied()
        .unwrap_or(0);
    let mut images: Vec<Option<Handle<Image>>> = Vec::new();
    let mut cursor_camera = None;
    for (entity, index, mut transform, mut camera, mut projection, image, _) in &mut cameras {
        let i = index.0;
        let picture = renderer.iter().position(|r| *r == i);
        let site = camera_of.iter().position(|c| *c == i);
        let focus = site
            .and_then(|s| views.focus.get(s))
            .copied()
            .unwrap_or(centre);
        transform.rotation = tuning.rotation();
        transform.translation = tuning.eye(focus, distance);
        if let Projection::Perspective(perspective) = projection.as_mut()
            && perspective.fov != tuning.fov
        {
            perspective.fov = tuning.fov;
        }
        // Before anyone stands (or with nobody at all), the first camera shows the world.
        let active = picture.is_some() || (renderer.is_empty() && i == 0);
        if camera.is_active != active {
            camera.is_active = active;
        }
        // The part of the screen this camera's picture covers, in pixels.
        let bounds = match picture {
            Some(g) if pictures > 1 => {
                let members: Vec<usize> = (0..views.group.len())
                    .filter(|s| views.group[*s] == g)
                    .collect();
                split::cells_bounds(&views.sites, &members, aspect)
            }
            _ => None,
        };
        let (viewport, sub_view) = match bounds {
            Some(rect) => {
                // Half screen heights → pixels, a pixel of margin for the soft edge.
                let to_pixels = |p: Vec2| (p / Vec2::new(aspect, 1.0) * 0.5 + 0.5) * full;
                let min = (to_pixels(rect.min) - 2.0).max(Vec2::ZERO).floor();
                let max = (to_pixels(rect.max) + 2.0).min(full).ceil();
                let size = (max - min).max(Vec2::ONE);
                if size.x >= full.x && size.y >= full.y {
                    (None, None)
                } else {
                    (
                        Some(Viewport {
                            physical_position: min.as_uvec2(),
                            physical_size: size.as_uvec2(),
                            ..default()
                        }),
                        Some(SubCameraView {
                            full_size: image_size,
                            offset: min,
                            size: size.as_uvec2(),
                        }),
                    )
                }
            }
            None => (None, None),
        };
        let same_viewport = match (&camera.viewport, &viewport) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.physical_position == b.physical_position && a.physical_size == b.physical_size
            }
            _ => false,
        };
        if !same_viewport {
            camera.viewport = viewport;
        }
        if camera.sub_camera_view != sub_view {
            camera.sub_camera_view = sub_view;
        }
        if images.len() <= i {
            images.resize(i + 1, None);
        }
        images[i] = image.map(|i| i.0.clone());
        // The mouse: the camera whose picture is under the cursor.
        if i == cursor_index {
            cursor_camera = Some(entity);
        }
    }
    for (entity, .., has_cursor) in &cameras {
        let wanted = cursor_camera == Some(entity);
        if wanted && !has_cursor {
            commands.entity(entity).insert(CursorCamera);
        } else if !wanted && has_cursor {
            commands.entity(entity).remove::<CursorCamera>();
        }
    }

    // 6. Tell the split-screen material what to show.
    let (Some(materials), Ok(node)) = (materials.as_mut(), nodes.single()) else {
        return;
    };
    let Some(first) = images.first().cloned().flatten() else {
        return;
    };
    // Which image each site shows: the one its picture's camera draws into.
    let image_of: Vec<usize> = views
        .group
        .iter()
        .map(|g| renderer.get(*g).copied().unwrap_or(0))
        .collect();
    let (settings, image_order) = if pictures > 1 {
        (
            composite::SplitSettings::from_views(&views.sites, &image_of, &views.divider),
            (0..composite::MAX_VIEWS).collect::<Vec<_>>(),
        )
    } else {
        // One picture: whichever camera renders it goes in the first slot.
        let only = renderer.first().copied().unwrap_or(0);
        (
            composite::SplitSettings::shared(),
            vec![only; composite::MAX_VIEWS],
        )
    };
    // Only touch the material when something changed: changing it re-sends it to the GPU.
    let Some(material) = materials.get(&node.0) else {
        return;
    };
    let wanted_image = |i: usize| {
        images
            .get(image_order[i])
            .cloned()
            .flatten()
            .unwrap_or_else(|| first.clone())
    };
    let same = material.settings == settings
        && (0..composite::MAX_VIEWS).all(|i| {
            let current = match i {
                0 => &material.view0,
                1 => &material.view1,
                2 => &material.view2,
                _ => &material.view3,
            };
            *current == wanted_image(i)
        });
    if same {
        return;
    }
    if let Some(mut material) = materials.get_mut(&node.0) {
        material.settings = settings;
        for i in 0..composite::MAX_VIEWS {
            if let Some(slot) = material.view_mut(i) {
                *slot = wanted_image(i);
            }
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

    #[test]
    fn the_shared_view_zooms_out_a_little_then_stops() {
        let tuning = CameraTuning::default();
        let aspect = 1.6;
        let close = [Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)];
        let (centre, distance, _) = shared_framing(&tuning, &close, 34.0, aspect);
        assert_eq!(centre, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(distance, 34.0, "close players keep the scrolled zoom");
        let apart = [Vec3::ZERO, Vec3::new(30.0, 0.0, -30.0)];
        let (_, distance, _) = shared_framing(&tuning, &apart, 34.0, aspect);
        assert!(distance > 34.0);
        let far = [Vec3::ZERO, Vec3::new(300.0, 0.0, 0.0)];
        let (_, distance, _) = shared_framing(&tuning, &far, 34.0, aspect);
        assert!((distance - 34.0 * tuning.shared_zoom_out).abs() < 1e-3);
        let (_, alone, _) = shared_framing(&tuning, &[Vec3::ONE], 34.0, aspect);
        assert_eq!(alone, 34.0);
    }

    #[test]
    fn players_are_ordered_by_slot() {
        let mut world = World::new();
        let a = world.spawn_empty().id();
        let b = world.spawn_empty().id();
        let order =
            players_in_order([(a, Some(&PlayerSlot(1))), (b, Some(&PlayerSlot(0)))].into_iter());
        assert_eq!(order, vec![b, a]);
    }
}
