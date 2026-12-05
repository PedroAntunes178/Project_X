//! The map on screen: the map image (kept in sync with `FloorMemory`), the mini-map in the top
//! right corner and the full map window (the map key, M by default).
//!
//! ## How the views are built
//! Both views show the same `Image` asset (`MapTexture`), drawn by `raster::MapCanvas`.
//! Each view is a small tree of UI nodes:
//!
//! ```text
//! frame   (fixed size, clips what's outside it: `Overflow::clip()`)
//! └ pivot (zero size, at the frame's centre, rotated with `UiTransform` to match the camera)
//!   └ image (the map, `ImageNode`, placed so the right spot is at the pivot)
//!     └ icons (small nodes at their image positions)
//! ```
//!
//! UI transforms apply to children too, so rotating the pivot turns the image *and* its icons
//! around the frame's centre. On the mini-map the players' position is at the centre, zoomed out
//! when needed so every co-op player is on it; on the full map the whole floor is centred and
//! scaled to fit.

use bevy::asset::RenderAssetUsages;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::components::{Dead, ModalWindow, Player};
use crate::core::grid::FloorGrid;
use crate::core::input::text_field_has_focus;
use crate::core::messages::FloorGenerated;
use crate::core::party::{ControlledBy, WindowOwner};
use crate::core::settings::Settings;
use crate::core::states::{AppState, PauseMenuOpen, RunState};
use crate::ui::api::key_name;

use super::api::ToggleMapRequested;
use super::raster::{IconKind, MapCanvas, MapIcon, floor_icons};

/// Side of the (square) mini-map, in logical pixels.
const MINI_MAP_SIZE: f32 = 200.0;
/// Mini-map zoom: screen pixels per map-image pixel. The image has 4 pixels per meter, so the
/// mini-map shows about 200 / (4 × 1.25) = 40 m across.
const MINI_MAP_ZOOM: f32 = 1.25;
/// The full map's frame takes this fraction of the window's shorter side.
const FULL_MAP_FRACTION: f32 = 0.82;

/// The mini-map lets the world show through a little; the full map is opaque.
const MINI_PANEL_COLOR: Color = Color::srgba(0.06, 0.06, 0.08, 0.82);
const FULL_PANEL_COLOR: Color = Color::srgb(0.06, 0.06, 0.08);
const BORDER_COLOR: Color = Color::srgb(0.55, 0.5, 0.4);
const TEXT_COLOR: Color = Color::srgb(0.85, 0.82, 0.75);

/// Draw the full map above the HUD and other UI (but below the bug report window).
const FULL_MAP_Z: GlobalZIndex = GlobalZIndex(1_000);

/// The map image shared by both views, and the canvas it is drawn from.
#[derive(Resource, Debug)]
pub(super) struct MapTexture {
    image: Handle<Image>,
    canvas: Option<MapCanvas>,
    /// Icons of seen things (players excluded), in image pixels.
    icons: Vec<MapIcon>,
    /// Bumped whenever `icons` change, so the views know to rebuild theirs.
    icons_version: u32,
}

impl FromWorld for MapTexture {
    /// `FromWorld` is like `Default`, but can read the world: here, to create the image asset.
    fn from_world(world: &mut World) -> Self {
        let image = world
            .resource_mut::<Assets<Image>>()
            .add(blank_image(UVec2::ONE));
        Self {
            image,
            canvas: None,
            icons: Vec::new(),
            icons_version: 0,
        }
    }
}

fn blank_image(size: UVec2) -> Image {
    Image::new_fill(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        // Keep the pixels on the CPU side too (`MAIN_WORLD`), so we can keep drawing into them.
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// Which view an image node belongs to.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MapView {
    Mini,
    Full,
}

/// The map image node of a view. `icons_version` = the icons it currently shows.
#[derive(Component, Debug)]
pub(super) struct MapImage {
    view: MapView,
    icons_version: Option<u32>,
}

/// The rotating node between a view's frame and its image.
#[derive(Component, Debug)]
pub(super) struct MapPivot;

/// Root of the mini-map.
#[derive(Component, Debug)]
pub(super) struct MiniMap;

/// Root of the full map window (has `ModalWindow`).
#[derive(Component, Debug)]
pub(super) struct FullMap;

/// An icon node. `player` is set for player icons (moved every frame).
#[derive(Component, Debug)]
pub(super) struct IconNode {
    player: Option<Entity>,
}

// ---------------------------------------------------------------------------------------------
// The map image
// ---------------------------------------------------------------------------------------------

/// Keeps the map image in sync with the floor and what's explored. A new floor gets a new
/// canvas, painted from `FloorMemory` at once: revisiting a floor shows the remembered map.
pub(super) fn update_map_texture(
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    mut texture: ResMut<MapTexture>,
    mut images: ResMut<Assets<Image>>,
) {
    let new_floor = floors.read().last().is_some();
    let Some(grid) = grid else {
        return;
    };
    let memory = run.as_deref().and_then(|run| run.memory(grid.depth));
    // Reborrow once: `ResMut` derefs to `MapTexture` on every `.` otherwise, which is fine but
    // makes the borrow checker unhappy when we use two fields at once.
    let texture = &mut *texture;

    let fresh = new_floor || texture.canvas.as_ref().is_none_or(|c| !c.matches(&grid));
    if fresh {
        texture.canvas = Some(MapCanvas::new(&grid));
    }
    let Some(canvas) = texture.canvas.as_mut() else {
        return;
    };
    let repainted = canvas.update(&grid, memory);
    if fresh || repainted {
        let size = canvas.frame.size;
        if let Some(mut image) = images.get_mut(&texture.image) {
            if fresh {
                *image = blank_image(size);
            }
            image.data = Some(canvas.pixels.clone());
        }
    }

    let icons = memory.map_or_else(Vec::new, |m| floor_icons(&grid, m, &canvas.frame));
    if fresh || icons != texture.icons {
        texture.icons = icons;
        texture.icons_version = texture.icons_version.wrapping_add(1);
    }
}

/// `OnExit(AppState::InRun)`: the next run starts with a fresh map.
pub(super) fn forget_map(mut texture: ResMut<MapTexture>) {
    texture.canvas = None;
    texture.icons.clear();
}

// ---------------------------------------------------------------------------------------------
// Spawning the views
// ---------------------------------------------------------------------------------------------

/// The pivot and image nodes of a view (see the module docs).
fn view_content(texture: &MapTexture, view: MapView) -> impl Bundle {
    (
        MapPivot,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(0),
            height: px(0),
            ..default()
        },
        UiTransform::default(),
        children![(
            Name::new("Map image"),
            MapImage {
                view,
                icons_version: None,
            },
            ImageNode::new(texture.image.clone()),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
        )],
    )
}

/// `OnEnter(AppState::InRun)`: the mini-map in the top right corner. It isn't a window (no
/// `ModalWindow`): it never freezes the game.
pub(super) fn spawn_mini_map(mut commands: Commands, texture: Res<MapTexture>) {
    commands.spawn((
        Name::new("Mini-map"),
        MiniMap,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            width: px(MINI_MAP_SIZE),
            height: px(MINI_MAP_SIZE),
            border: px(2).all(),
            border_radius: BorderRadius::all(px(10)),
            // Clip the (much bigger) map image to the frame.
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(MINI_PANEL_COLOR),
        BorderColor::all(BORDER_COLOR),
        children![view_content(&texture, MapView::Mini)],
    ));
}

/// `close_hint`: the keys that close the map, as the player has bound them ("M or Esc").
fn spawn_full_map(
    commands: &mut Commands,
    texture: &MapTexture,
    depth: u32,
    window_side: f32,
    close_hint: String,
) -> Entity {
    let side = (window_side * FULL_MAP_FRACTION).max(100.0);
    let text = |content: String, size: f32| {
        (
            Text::new(content),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(TEXT_COLOR),
        )
    };
    let legend = "Yellow: stairs   Brown: chest (gold rim: locked)   Cyan: NPC   \
                  Green: station   Orange: locked door   White: you   Purple: secret wall";
    commands
        .spawn((
            Name::new("Full map"),
            FullMap,
            // A window: the game freezes while it is open.
            ModalWindow,
            FULL_MAP_Z,
            DespawnOnExit(AppState::InRun),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(8),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.9)),
            children![
                text(format!("Map: floor {depth}"), 22.0),
                (
                    Node {
                        width: px(side),
                        height: px(side),
                        border: px(2).all(),
                        border_radius: BorderRadius::all(px(8)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(FULL_PANEL_COLOR),
                    BorderColor::all(BORDER_COLOR),
                    children![view_content(texture, MapView::Full)],
                ),
                (
                    // As wide as the map at most; longer lines wrap.
                    Node {
                        max_width: px(side),
                        ..default()
                    },
                    children![text(legend.to_string(), 13.0)],
                ),
                text(format!("{close_hint}: close"), 13.0),
            ],
        ))
        .id()
}

/// Opens the full map with the map key and closes it with the map key or the pause key (Esc).
///
/// The full map is the window of the player who opened it (`WindowOwner`):
/// - the map key opens it for the keyboard player (in single-player: the only player); a
///   controller's map button sends [`ToggleMapRequested`] for that controller's player instead
///   (the UI does that);
/// - only the owner's map key or button closes it again; another player's does nothing while it
///   is open;
/// - the pause key (Esc, or a controller's B or Start) closes it too. The UI already makes sure
///   that only the owner's device can press it while the map is open.
///
/// Runs in `Update` in every `PauseState`: opening the map freezes the game, and it must still be
/// possible to close it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn toggle_full_map(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    os_windows: Query<&Window>,
    window_entities: Query<(), With<Window>>,
    open: Query<(Entity, Option<&WindowOwner>), With<FullMap>>,
    other_windows: Query<(), (With<ModalWindow>, Without<FullMap>)>,
    players: Query<(Entity, Option<&ControlledBy>), With<Player>>,
    pause_menu: Res<PauseMenuOpen>,
    texture: Res<MapTexture>,
    run: Option<Res<RunState>>,
    mut requests: MessageReader<ToggleMapRequested>,
) {
    // Who asks for the map this frame. `None`: the map key with no player to give it to (a demo
    // without players); that map belongs to everyone.
    let mut wanted: Vec<Option<Entity>> = requests.read().map(|r| Some(r.player)).collect();
    // Typing in a text field (bug report, profile name...) must not toggle the map.
    let typing = text_field_has_focus(focus.as_deref(), &window_entities);
    if !typing && keys.just_pressed(settings.keys.map) {
        let keyboard_player = players
            .iter()
            .filter(|(_, device)| device.is_none_or(|d| d.0.uses_keyboard()))
            .map(|(player, _)| player)
            .min();
        wanted.push(keyboard_player);
    }
    let close_key = !typing && keys.just_pressed(settings.keys.pause);

    if !open.is_empty() {
        // Is it the owner (or a map that belongs to everyone) asking?
        let owner_asks = open.iter().any(|(_, owner)| {
            wanted.iter().any(|asker| match (owner, asker) {
                (Some(owner), Some(asker)) => owner.0 == *asker,
                _ => true,
            })
        });
        if owner_asks || close_key {
            for (entity, _) in &open {
                commands.entity(entity).despawn();
            }
            if close_key {
                // This Esc press was for the map: don't let the pause menu see it too.
                keys.clear_just_pressed(settings.keys.pause);
            }
        }
        return;
    }
    // Only one window at a time, and not over the pause menu.
    let Some(&owner) = wanted.first() else {
        return;
    };
    if pause_menu.0 || !other_windows.is_empty() {
        return;
    }
    let side = os_windows
        .iter()
        .next()
        .map_or(600.0, |w| w.width().min(w.height()));
    let depth = run.map_or(0, |run| run.depth);
    let close_hint = format!(
        "{} or {}",
        key_name(settings.keys.map),
        key_name(settings.keys.pause)
    );
    let map = spawn_full_map(&mut commands, &texture, depth, side, close_hint);
    if let Some(owner) = owner {
        commands.entity(map).insert(WindowOwner(owner));
    }
}

// ---------------------------------------------------------------------------------------------
// Updating the views
// ---------------------------------------------------------------------------------------------

/// The UI rotation that turns the map so the camera's view direction points up. The map image
/// has world +x to the right and world +z down; `UiTransform` rotates clockwise on screen.
fn camera_rotation(camera: Option<&GlobalTransform>) -> Rot2 {
    let Some(camera) = camera else {
        return Rot2::IDENTITY;
    };
    let forward = camera.forward();
    let flat = Vec2::new(forward.x, forward.z);
    let Some(direction) = flat.try_normalize() else {
        return Rot2::IDENTITY; // looking straight down: keep north up
    };
    // Turn `direction` onto "up" (0, -1) in image space.
    Rot2::radians(Vec2::NEG_Y.to_angle() - direction.to_angle())
}

/// Places, sizes and rotates every view's image, and keeps its icons up to date.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_views(
    mut commands: Commands,
    texture: Res<MapTexture>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    players: Query<(Entity, &GlobalTransform), (With<Player>, Without<Dead>)>,
    frames: Query<&ComputedNode>,
    mut pivots: Query<(&mut UiTransform, &ChildOf), With<MapPivot>>,
    mut images: Query<(
        Entity,
        &mut MapImage,
        &mut Node,
        &ChildOf,
        Option<&Children>,
    )>,
    mut icons: Query<(&IconNode, &mut Node), Without<MapImage>>,
) {
    let Some(canvas) = texture.canvas.as_ref() else {
        return;
    };
    let frame = canvas.frame;
    let size = frame.size.as_vec2();
    let camera = cameras
        .iter()
        .find(|(camera, _)| camera.is_active)
        .map(|(_, transform)| transform);
    let rotation = camera_rotation(camera);

    // The mini-map follows the players (their average position, so co-op works too).
    let player_pixels: Vec<(Entity, Vec2)> = players
        .iter()
        .map(|(entity, transform)| {
            let at = transform.translation();
            (entity, frame.to_pixel(Vec2::new(at.x, at.z)))
        })
        .collect();
    let centre = if player_pixels.is_empty() {
        size / 2.0
    } else {
        player_pixels.iter().map(|(_, p)| *p).sum::<Vec2>() / player_pixels.len() as f32
    };

    for (image_entity, mut image, mut node, pivot_link, children) in &mut images {
        let Ok((mut pivot_transform, frame_link)) = pivots.get_mut(pivot_link.parent()) else {
            continue;
        };
        pivot_transform.rotation = rotation;

        let (zoom, focus) = match image.view {
            // Zoomed out as far as needed to show every player (co-op), never in closer than usual.
            MapView::Mini => (mini_map_zoom(&player_pixels, centre), centre),
            MapView::Full => {
                // Fit the whole image in the frame, whatever the rotation: its diagonal must fit.
                // `ComputedNode::size` is in physical pixels; Node sizes are logical.
                let side = frames.get(frame_link.parent()).map_or(400.0, |computed| {
                    computed.size().min_element() * computed.inverse_scale_factor()
                });
                ((side - 8.0).max(1.0) / size.length(), size / 2.0)
            }
        };
        node.width = px(size.x * zoom);
        node.height = px(size.y * zoom);
        node.left = px(-focus.x * zoom);
        node.top = px(-focus.y * zoom);

        let icon_size = match image.view {
            MapView::Mini => 7.0,
            MapView::Full => 11.0,
        };
        // Rebuild the icons when what's seen changed or players came or went.
        let player_icons = children.map_or(0, |children| {
            children
                .iter()
                .filter(|c| icons.get(*c).is_ok_and(|(icon, _)| icon.player.is_some()))
                .count()
        });
        if image.icons_version != Some(texture.icons_version) || player_icons != player_pixels.len()
        {
            image.icons_version = Some(texture.icons_version);
            commands.entity(image_entity).despawn_related::<Children>();
            commands.entity(image_entity).with_children(|parent| {
                for icon in &texture.icons {
                    parent.spawn(icon_bundle(icon.kind, icon.pixel * zoom, icon_size, None));
                }
                for &(player, pixel) in &player_pixels {
                    parent.spawn(icon_bundle(
                        IconKind::Player,
                        pixel * zoom,
                        icon_size * 1.3,
                        Some(player),
                    ));
                }
            });
            continue;
        }
        // Otherwise just move the icons (zoom may change with the window size; players move).
        let Some(children) = children else {
            continue;
        };
        let mut static_icons = texture.icons.iter();
        for child in children.iter() {
            let Ok((icon, mut icon_node)) = icons.get_mut(child) else {
                continue;
            };
            let (pixel, side) = match icon.player {
                Some(player) => {
                    let Some((_, p)) = player_pixels.iter().find(|(e, _)| *e == player) else {
                        continue;
                    };
                    (*p, icon_size * 1.3)
                }
                None => {
                    let Some(icon) = static_icons.next() else {
                        continue;
                    };
                    (icon.pixel, icon_size)
                }
            };
            place_icon(&mut icon_node, pixel * zoom, side);
        }
    }
}

/// The mini-map's zoom: [`MINI_MAP_ZOOM`], or less, so every player (map-image pixels in
/// `players`, around `centre`) stays inside the frame.
fn mini_map_zoom(players: &[(Entity, Vec2)], centre: Vec2) -> f32 {
    // Room from the frame's centre to its edge for an icon (logical pixels), minus a margin.
    const ROOM: f32 = MINI_MAP_SIZE * 0.5 - 16.0;
    let farthest = players
        .iter()
        .map(|(_, pixel)| pixel.distance(centre))
        .fold(0.0, f32::max);
    if farthest * MINI_MAP_ZOOM <= ROOM {
        MINI_MAP_ZOOM
    } else {
        // The map turns with the camera, so the distance (not x or y alone) has to fit.
        (ROOM / farthest).clamp(0.05, MINI_MAP_ZOOM)
    }
}

/// Shows the mini-map only while the full map is closed.
pub(super) fn hide_mini_map_under_full_map(
    full: Query<(), With<FullMap>>,
    mut minis: Query<&mut Visibility, With<MiniMap>>,
) {
    let shown = full.is_empty();
    for mut visibility in &mut minis {
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn place_icon(node: &mut Node, at: Vec2, side: f32) {
    node.left = px(at.x - side / 2.0);
    node.top = px(at.y - side / 2.0);
    node.width = px(side);
    node.height = px(side);
}

/// What an icon looks like: fill colour, rim colour, round or square.
fn icon_style(kind: IconKind) -> (Color, Color, bool) {
    let rim = Color::srgb(0.1, 0.08, 0.06);
    match kind {
        IconKind::Stairs => (Color::srgb(1.0, 0.85, 0.2), rim, false),
        IconKind::Chest => (Color::srgb(0.6, 0.38, 0.18), rim, false),
        IconKind::LockedChest => (
            Color::srgb(0.6, 0.38, 0.18),
            Color::srgb(1.0, 0.8, 0.2),
            false,
        ),
        IconKind::OpenedChest => (
            Color::srgba(0.6, 0.38, 0.18, 0.4),
            Color::srgba(0.1, 0.08, 0.06, 0.4),
            false,
        ),
        IconKind::Npc => (Color::srgb(0.3, 0.9, 0.95), rim, true),
        IconKind::Station => (Color::srgb(0.45, 0.8, 0.4), rim, true),
        IconKind::LockedDoor => (Color::srgb(1.0, 0.55, 0.1), rim, false),
        IconKind::Player => (Color::WHITE, Color::srgb(0.15, 0.35, 0.9), true),
    }
}

fn icon_bundle(kind: IconKind, at: Vec2, side: f32, player: Option<Entity>) -> impl Bundle {
    let (fill, rim, round) = icon_style(kind);
    let mut node = Node {
        position_type: PositionType::Absolute,
        border: px(1.5).all(),
        border_radius: if round {
            BorderRadius::MAX
        } else {
            BorderRadius::all(px(1.5))
        },
        ..default()
    };
    place_icon(&mut node, at, side);
    (
        IconNode { player },
        node,
        BackgroundColor(fill),
        BorderColor::all(rim),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_direction_points_up_on_the_map() {
        // A camera looking along +z (world) must turn image +y (down) into up: half a turn.
        let camera = GlobalTransform::from(
            Transform::from_xyz(0.0, 10.0, 0.0).looking_to(Vec3::new(0.0, -1.0, 1.0), Vec3::Y),
        );
        let rotation = camera_rotation(Some(&camera));
        let up = rotation * Vec2::Y; // image +y = world +z = where the camera looks
        assert!((up - Vec2::NEG_Y).length() < 1e-4, "{up}");

        // Looking along -z (world) = image up already: no rotation.
        let camera = GlobalTransform::from(
            Transform::from_xyz(0.0, 10.0, 0.0).looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y),
        );
        let rotation = camera_rotation(Some(&camera));
        assert!(rotation.as_radians().abs() < 1e-4);

        // Straight down: no rotation, and no NaN.
        let camera = GlobalTransform::from(
            Transform::from_xyz(0.0, 10.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::Z),
        );
        assert!(camera_rotation(Some(&camera)).as_radians().is_finite());
    }

    #[test]
    fn the_mini_map_zooms_out_to_show_every_player() {
        let mut world = World::new();
        let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
        let close = [(a, Vec2::new(100.0, 100.0)), (b, Vec2::new(110.0, 100.0))];
        assert_eq!(
            mini_map_zoom(&close, Vec2::new(105.0, 100.0)),
            MINI_MAP_ZOOM
        );
        let far = [(a, Vec2::new(0.0, 100.0)), (b, Vec2::new(400.0, 100.0))];
        let zoom = mini_map_zoom(&far, Vec2::new(200.0, 100.0));
        assert!(zoom < MINI_MAP_ZOOM);
        assert!(200.0 * zoom <= MINI_MAP_SIZE * 0.5);
        assert_eq!(mini_map_zoom(&[], Vec2::ZERO), MINI_MAP_ZOOM);
    }
}
