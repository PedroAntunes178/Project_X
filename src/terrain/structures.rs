//! Draws the buildings of the current floor (`FloorLayout::structures`, see
//! `core::structures`): wall pieces, corner posts, floor tiles and furniture, each a `Model`
//! entity in the building's own regular frame (the grid under it was fitted to the walls by
//! `world_gen`).
//!
//! **Fog of war:** a piece is shown once any grid point around it has been explored (the
//! point under it and that point's neighbours). One point is not enough: the point nearest a
//! wall piece can lie just outside the building, and a player inside never sees it.
//!
//! **Walls out of the way:** the camera looks down at an angle, so the walls between it and a
//! player inside would hide the player. While any player is inside a building, its walls that
//! face the camera sink to a low stub (smoothly, with `SecondOrder`), and rise again when
//! everyone has left. There are no roofs.

use std::f32::consts::FRAC_PI_2;
use std::hash::{Hash, Hasher};

use bevy::prelude::*;

use super::variety::{Choices, Decor};
use crate::core::components::{Model, Player};
use crate::core::grid::{FloorGrid, LAYER_HEIGHT, PointId};
use crate::core::ids::ModelId;
use crate::core::messages::FloorGenerated;
use crate::core::motion::{MotionParams, SecondOrder, facing_rotation, sanitize_dt};
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};
use crate::core::structures::{
    MODULE, Side, StructureDef, StructureLook, StructurePlan, WallKind,
};
use crate::world_gen::api::{FloorLayout, PlacedStructure};

/// How tall a lowered wall stays (fraction of its height): a stub that still shows the outline.
const LOWERED: f32 = 0.12;
/// A wall faces the camera when its outward direction and the direction to the camera (both
/// on the ground plane) agree at least this much (cosine).
const FACES_CAMERA: f32 = 0.2;
/// The door leaf inside KayKit's doorway pieces (a part named `<piece>_door`, hinged at its
/// origin) is swung open by this angle: doorways are always walkable, so they look open.
const DOOR_OPEN_ANGLE: f32 = -1.7;
/// How walls sink and rise.
const LOWERING: MotionParams = MotionParams::new(2.5, 1.0, 0.0);
/// Floor tiles sit this far above the ground (meters), so they don't flicker with it.
const TILE_LIFT: f32 = 0.03;
/// Furniture next to a wall is pushed this far towards it from the middle of its module.
const FURNITURE_TO_WALL: f32 = 0.35;

pub fn build(app: &mut App) {
    app.init_resource::<BuildingSizes>().add_systems(
        Update,
        (
            spawn_structures,
            show_explored_pieces,
            open_doors,
            lower_walls_in_front,
        )
            .chain()
            .run_if(in_state(AppState::InRun)),
    );
}

/// Half the size (meters, own space) of each building of the current floor, by index in
/// `FloorLayout::structures`: to tell whether a player is inside.
#[derive(Resource, Debug, Default)]
struct BuildingSizes(Vec<Vec2>);

/// On every piece of a building: the grid points that reveal it (see the module docs).
#[derive(Component, Debug)]
struct StructurePiece {
    shown_by: Vec<PointId>,
}

/// On wall pieces and corner posts: they sink while a player is inside and they face the camera.
#[derive(Component, Debug)]
struct Lowerable {
    /// Index in `FloorLayout::structures`.
    building: usize,
    /// Pointing out of the building (world x, z; length 1 for walls, longer for corners).
    outward: Vec2,
    /// The piece's scale when standing.
    full: Vec3,
    height: SecondOrder<f32>,
}

/// Removes ground decorations (grass, rocks) from quads inside buildings: they would poke
/// through the floor tiles.
pub fn clear_indoor_decor(grid: &FloorGrid, layout: &FloorLayout, choices: &mut Choices) {
    let indoors: std::collections::HashSet<PointId> = layout
        .structures
        .iter()
        .flat_map(|s| s.inside.iter().chain(&s.outline).copied())
        .collect();
    if indoors.is_empty() {
        return;
    }
    for (q, quad) in grid.quads.iter().enumerate() {
        if quad.iter().any(|c| indoors.contains(c)) {
            choices.decor.insert(q as u32, (Decor::None, 0.0));
        }
    }
}

/// Spawns the pieces of every building when a floor is generated (and despawns the old ones).
fn spawn_structures(
    mut commands: Commands,
    mut generated: MessageReader<FloorGenerated>,
    layout: Option<Res<FloorLayout>>,
    grid: Option<Res<FloorGrid>>,
    defs: Res<Registry<StructureDef>>,
    old: Query<Entity, With<StructurePiece>>,
    mut sizes: ResMut<BuildingSizes>,
) {
    if generated.read().last().is_none() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    sizes.0.clear();
    let (Some(layout), Some(grid)) = (layout, grid) else {
        return;
    };
    for (index, placed) in layout.structures.iter().enumerate() {
        let plan = defs
            .get(placed.id)
            .and_then(|def| Some((def, StructurePlan::parse(def.layout).ok()?)));
        // world_gen only places structures that are registered and parse.
        let Some((def, plan)) = plan else {
            sizes.0.push(Vec2::ZERO);
            continue;
        };
        sizes.0.push(plan.half_extent());
        spawn_building(&mut commands, &grid, index, placed, def, &plan);
    }
}

fn spawn_building(
    commands: &mut Commands,
    grid: &FloorGrid,
    index: usize,
    placed: &PlacedStructure,
    def: &StructureDef,
    plan: &StructurePlan,
) {
    let look = &def.look;
    let y = placed.level as f32 * LAYER_HEIGHT;
    let stretch = MODULE / look.piece_width;
    let wall_scale = Vec3::new(stretch, look.scale, look.scale);
    let spawn = |commands: &mut Commands, model: ModelId, local: Vec2, lift: f32, turn: f32, scale: Vec3| {
        let at = placed.to_world(local);
        let point = grid
            .nearest_point(Vec3::new(at.x, 0.0, at.y))
            .unwrap_or(placed.door);
        let mut shown_by = vec![point];
        shown_by.extend(grid.neighbors[point.index()].iter().copied());
        let transform = Transform::from_xyz(at.x, y + lift, at.y)
            .with_rotation(Quat::from_rotation_y(placed.angle + turn))
            .with_scale(scale);
        commands
            .spawn((
                StructurePiece { shown_by },
                Model(model),
                transform,
                // Hidden until `show_explored_pieces` sees it explored: no flicker.
                Visibility::Hidden,
                DespawnOnExit(AppState::InRun),
            ))
            .id()
    };

    // Floor tiles.
    for x in 0..plan.size.x {
        for z in 0..plan.size.y {
            let centre = plan.cell_centre(UVec2::new(x, z));
            let scale = Vec3::new(stretch, look.scale, stretch);
            spawn(commands, look.floor, centre, TILE_LIFT, 0.0, scale);
        }
    }

    // Walls (the slots as built: an abandoned building's broken walls are gaps).
    for slot in &placed.walls {
        let centre = plan.slot_centre(slot.side, slot.index);
        let along_z = matches!(slot.side, Side::East | Side::West);
        let turn = if along_z { FRAC_PI_2 } else { 0.0 };
        let outward = placed.direction_to_world(slot.side.outward());
        let (model, scale) = match slot.kind {
            WallKind::Wall => (pick_wall(look, placed, centre), wall_scale),
            WallKind::Window => (look.window, wall_scale),
            WallKind::Door => (look.doorway, wall_scale),
            WallKind::Gap => match look.rubble {
                Some(rubble) => (rubble, Vec3::splat(look.scale * 0.6)),
                None => continue,
            },
        };
        let entity = spawn(commands, model, centre, 0.0, turn, scale);
        if slot.kind != WallKind::Gap {
            commands
                .entity(entity)
                .insert(lowerable(index, outward, scale));
        }
    }

    // Corner posts.
    for corner in plan.corners() {
        let outward = placed.direction_to_world(corner / plan.half_extent());
        let scale = Vec3::splat(look.scale);
        let entity = spawn(commands, look.corner, corner, 0.0, 0.0, scale);
        commands
            .entity(entity)
            .insert(lowerable(index, outward, scale));
    }

    // Furniture, pushed against the walls it stands next to and facing into the room.
    for &(cell, letter) in &plan.cells {
        let Some(&(_, model)) = def.furniture.iter().find(|(c, _)| *c == letter) else {
            continue; // `N` and other spots without furniture
        };
        let mut push = Vec2::ZERO;
        if cell.x == 0 {
            push.x -= 1.0;
        }
        if cell.x + 1 == plan.size.x {
            push.x += 1.0;
        }
        if cell.y == 0 {
            push.y -= 1.0;
        }
        if cell.y + 1 == plan.size.y {
            push.y += 1.0;
        }
        let centre = plan.cell_centre(cell) + push * FURNITURE_TO_WALL;
        // Face away from the wall behind (or towards the middle of the room).
        let inward = if push != Vec2::ZERO { -push } else { -plan.cell_centre(cell) };
        let turn = facing_rotation(Vec3::new(inward.x, 0.0, inward.y))
            .map_or(0.0, |q| q.to_euler(EulerRot::YXZ).0);
        spawn(commands, model, centre, 0.0, turn, Vec3::splat(look.scale));
    }
}

/// Shows the pieces whose points have been explored (explored ground stays shown).
fn show_explored_pieces(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    mut pieces: Query<(&StructurePiece, &mut Visibility)>,
) {
    let (Some(grid), Some(run)) = (grid, run) else {
        return;
    };
    let memory = run.memory(grid.depth);
    for (piece, mut visibility) in &mut pieces {
        let shown = memory.is_some_and(|m| piece.shown_by.iter().any(|&p| m.is_explored(p)));
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Swings the door leaf of every new doorway piece open (its glTF parts arrive a few frames
/// after the piece is spawned, as `Name`d children).
fn open_doors(mut parts: Query<(&Name, &mut Transform), Added<Name>>) {
    for (name, mut transform) in &mut parts {
        if name.as_str().starts_with("wall_doorway") && name.as_str().ends_with("_door") {
            transform.rotation = Quat::from_rotation_y(DOOR_OPEN_ANGLE);
        }
    }
}

fn lowerable(building: usize, outward: Vec2, full: Vec3) -> Lowerable {
    Lowerable {
        building,
        outward,
        full,
        height: SecondOrder::new(LOWERING, 1.0),
    }
}

/// The plain wall, or now and then one of the look's variants (cosmetic: a hash of the
/// building and the wall's place, never `RunRng`).
fn pick_wall(look: &StructureLook, placed: &PlacedStructure, local: Vec2) -> ModelId {
    if look.wall_variants.is_empty() {
        return look.wall;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    placed.id.hash(&mut hasher);
    placed.centre.x.to_bits().hash(&mut hasher);
    placed.centre.y.to_bits().hash(&mut hasher);
    local.x.to_bits().hash(&mut hasher);
    local.y.to_bits().hash(&mut hasher);
    let roll = (hasher.finish() % 100) as usize;
    // About a third of the walls are variants.
    if roll < 66 {
        look.wall
    } else {
        look.wall_variants[roll % look.wall_variants.len()]
    }
}

/// Sinks the camera-facing walls of every building a player stands in, and raises the rest.
fn lower_walls_in_front(
    time: Res<Time>,
    layout: Option<Res<FloorLayout>>,
    sizes: Res<BuildingSizes>,
    players: Query<&Transform, (With<Player>, Without<Lowerable>)>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut walls: Query<(&mut Lowerable, &mut Transform)>,
) {
    let Some(layout) = layout else {
        return;
    };
    let dt = sanitize_dt(time.delta_secs());
    // Towards the camera, on the ground plane (the camera looks along its -Z).
    let to_camera = cameras
        .iter()
        .next()
        .map(|camera| {
            let back = camera.back();
            Vec2::new(back.x, back.z).normalize_or_zero()
        })
        .unwrap_or(Vec2::new(1.0, 1.0).normalize());
    let occupied: Vec<bool> = layout
        .structures
        .iter()
        .zip(&sizes.0)
        .map(|(placed, &half)| {
            players.iter().any(|t| {
                let l = placed.to_local(Vec2::new(t.translation.x, t.translation.z));
                l.x.abs() < half.x && l.y.abs() < half.y
            })
        })
        .collect();
    for (mut wall, mut transform) in &mut walls {
        let inside = occupied.get(wall.building).copied().unwrap_or(false);
        let faces_camera = wall.outward.normalize_or_zero().dot(to_camera) > FACES_CAMERA;
        let target = if inside && faces_camera { LOWERED } else { 1.0 };
        let height = wall.height.update(dt, target).clamp(0.02, 1.2);
        let scale = Vec3::new(wall.full.x, wall.full.y * height, wall.full.z);
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}
