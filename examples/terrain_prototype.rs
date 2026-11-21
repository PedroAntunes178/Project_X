//! Terrain prototype: a floating island built from Blender blocks on a distorted grid.
//!
//! `cargo run --example terrain_prototype`
//!
//! Controls: R = new seed, G = show/hide the grid, Left/Right = orbit, mouse wheel = zoom.
//! `SEED=42` picks the first seed; `GRID=1` starts with the grid shown;
//! `SCREENSHOT=out.png` saves a screenshot and quits.
//!
//! How it works (the "dual grid" technique from Townscaper / Bad North):
//!
//! 1. **Distorted grid.** A square grid of corner points, each pushed around by smooth noise and
//!    then lightly relaxed. Every cell is still a quad with 4 neighbours, but none is square.
//! 2. **Data on the corners.** Each corner stores a height level (0 = no ground / abyss).
//! 3. **Blocks on the cells.** For each cell and each height layer, the 4 corners say which are
//!    "solid" at that layer. That 4-bit mask picks one of 5 Blender blocks (+ a 90° rotation),
//!    exactly like marching squares. See `tools/blender/terrain_blocks.py`.
//! 4. **Deformation.** Blocks are modelled as unit squares. Each vertex is stretched into the
//!    cell's real (irregular) quad with bilinear interpolation, so the square blocks become
//!    organic shapes that still line up perfectly with their neighbours (they share corners).
//!
//! This is a throwaway experiment: once the look is right, the real version goes into `core`
//! (the floor as a graph of cells) and `world_gen`.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    gltf::{Gltf, GltfMesh},
    input::mouse::MouseWheel,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::{
        render_resource::PrimitiveTopology,
        view::screenshot::{Screenshot, save_to_disk},
    },
};
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

/// Cells per side. The grid has `CELLS + 1` corner points per side.
const CELLS: usize = 28;
/// Size of an undistorted cell in meters.
const CELL_SIZE: f32 = 2.0;
/// Height of one terrain layer in meters.
const LAYER_HEIGHT: f32 = 1.6;
/// Highest corner level. Level 0 means "no ground here" (the abyss around the island).
const MAX_LEVEL: u8 = 4;
/// How far the island's bottom cliffs reach down into the abyss.
const ISLAND_DEPTH: f32 = 5.0;
/// Smooth, large-scale distortion of the corners (fraction of a cell).
const WARP: f32 = 0.45;
/// Small random jitter of each corner (fraction of a cell).
const JITTER: f32 = 0.15;
/// Relaxation passes that even out skinny cells after distorting.
const RELAX_STEPS: usize = 2;

const ABYSS: Color = Color::srgb(0.05, 0.05, 0.09);

fn main() {
    let seed = std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Terrain prototype".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(ABYSS))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.7, 0.75, 1.0),
            brightness: 250.0,
            ..default()
        })
        .insert_resource(generate(seed))
        .insert_resource(ShowGrid(std::env::var("GRID").is_ok()))
        .insert_resource(Orbit {
            yaw: 0.8,
            distance: 70.0,
        })
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                load_blocks.run_if(not(resource_exists::<Blocks>)),
                rebuild_terrain.run_if(resource_exists::<Blocks>),
                controls,
                update_camera,
                draw_grid,
                screenshot_and_quit,
            ),
        )
        .run();
}

// ---------------------------------------------------------------------------------------------
// Resources and components
// ---------------------------------------------------------------------------------------------

/// The Blender file with the blocks, while it loads.
#[derive(Resource)]
struct BlockFile(Handle<Gltf>);

/// One block's geometry, copied out of the loaded glTF so we can deform it.
struct Block {
    positions: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// The 5 block shapes, by corner bitmask (1, 3, 5, 7, 15).
#[derive(Resource)]
struct Blocks(HashMap<u8, Block>);

/// The generated floor: corner positions and heights. Changing it rebuilds the mesh.
#[derive(Resource)]
struct Terrain {
    seed: u64,
    /// Corner positions on the ground plane (x, z), `(CELLS + 1)²` of them.
    corners: Vec<Vec2>,
    /// Height level per corner.
    heights: Vec<u8>,
}

#[derive(Resource)]
struct ShowGrid(bool);

#[derive(Resource)]
struct Orbit {
    yaw: f32,
    distance: f32,
}

#[derive(Resource)]
struct TerrainMaterial(Handle<StandardMaterial>);

#[derive(Component)]
struct TerrainMesh;

#[derive(Component)]
struct HelpText;

fn corner_index(x: usize, z: usize) -> usize {
    z * (CELLS + 1) + x
}

// ---------------------------------------------------------------------------------------------
// Generation (pure functions, no ECS)
// ---------------------------------------------------------------------------------------------

/// Builds the distorted grid and the corner heights for `seed`.
fn generate(seed: u64) -> Terrain {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let side = CELLS + 1;
    let half = CELLS as f32 * CELL_SIZE / 2.0;

    // 1. Distorted grid: regular points + smooth warp + a little jitter (border stays straight).
    let mut corners = Vec::with_capacity(side * side);
    for z in 0..side {
        for x in 0..side {
            let base = Vec2::new(x as f32, z as f32) * CELL_SIZE - Vec2::splat(half);
            let on_border = x == 0 || z == 0 || x == CELLS || z == CELLS;
            if on_border {
                corners.push(base);
                continue;
            }
            let warp = Vec2::new(
                value_noise(seed, 1, x as f32 / 5.0, z as f32 / 5.0) * 2.0 - 1.0,
                value_noise(seed, 2, x as f32 / 5.0, z as f32 / 5.0) * 2.0 - 1.0,
            ) * WARP;
            let jitter = Vec2::new(
                rng.random_range(-JITTER..JITTER),
                rng.random_range(-JITTER..JITTER),
            );
            corners.push(base + (warp + jitter) * CELL_SIZE);
        }
    }

    // 2. Relaxation: move each inner corner part of the way towards the average of its four
    //    neighbours. This evens out very thin or skewed cells without undoing the warp.
    for _ in 0..RELAX_STEPS {
        let previous = corners.clone();
        for z in 1..CELLS {
            for x in 1..CELLS {
                let average = (previous[corner_index(x - 1, z)]
                    + previous[corner_index(x + 1, z)]
                    + previous[corner_index(x, z - 1)]
                    + previous[corner_index(x, z + 1)])
                    / 4.0;
                let i = corner_index(x, z);
                corners[i] = previous[i].lerp(average, 0.3);
            }
        }
    }

    // 3. Heights: rolling noise, pulled down towards the edges so the floor is an island.
    let mut heights = Vec::with_capacity(side * side);
    for z in 0..side {
        for x in 0..side {
            let (fx, fz) = (x as f32, z as f32);
            let noise = 0.55 * value_noise(seed, 3, fx / 6.0, fz / 6.0)
                + 0.3 * value_noise(seed, 4, fx / 3.0, fz / 3.0)
                + 0.15 * value_noise(seed, 5, fx / 1.5, fz / 1.5);
            // The island's outline also wobbles, so it isn't a circle.
            let centre = CELLS as f32 / 2.0;
            let wobble = 0.75 + 0.5 * value_noise(seed, 6, fx / 4.0, fz / 4.0);
            let distance = Vec2::new(fx - centre, fz - centre).length() / centre / wobble;
            let height = 0.2 + 1.1 * noise - 0.9 * distance * distance;
            let level = (height * MAX_LEVEL as f32)
                .round()
                .clamp(0.0, MAX_LEVEL as f32) as u8;
            let on_border = x == 0 || z == 0 || x == CELLS || z == CELLS;
            heights.push(if on_border { 0 } else { level });
        }
    }

    Terrain {
        seed,
        corners,
        heights,
    }
}

/// Smooth noise in 0..1: random values on an integer lattice, blended with smoothstep.
fn value_noise(seed: u64, channel: u64, x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (tx, tz) = (smoothstep(x - x0), smoothstep(z - z0));
    let at = |dx: f32, dz: f32| lattice(seed, channel, (x0 + dx) as i64, (z0 + dz) as i64);
    let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * tx;
    let bottom = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * tx;
    top + (bottom - top) * tz
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A random value in 0..1 for a lattice point (a small integer hash, "splitmix64").
fn lattice(seed: u64, channel: u64, x: i64, z: i64) -> f32 {
    let mut h = seed ^ channel.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= (x as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= (z as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// For a 4-bit corner mask, which block shape to use and how many 90° turns it needs.
///
/// Turning a block once moves corner `i` to corner `i + 1`, so its mask bits rotate by one.
fn block_for_mask(mask: u8) -> (u8, u32) {
    for shape in [1u8, 3, 5, 7, 15] {
        for turns in 0..4 {
            let rotated = ((shape << turns) | (shape >> (4 - turns))) & 0b1111;
            if rotated == mask {
                return (shape, turns);
            }
        }
    }
    unreachable!("every non-empty 4-bit mask is a rotation of one of the 5 shapes")
}

/// Turns a block-space point 90° so that corner `i` ends up where corner `i + 1` was.
/// Corners: 0 = (-x, -z), 1 = (+x, -z), 2 = (+x, +z), 3 = (-x, +z).
fn turn(p: Vec3) -> Vec3 {
    Vec3::new(-p.z, p.y, p.x)
}

/// Places a block-space point (x, z in -0.5..0.5) inside the quad with corners `q` (same order
/// as the block corners). This bilinear map is what bends the square blocks to the grid.
fn bilinear(q: [Vec2; 4], x: f32, z: f32) -> Vec2 {
    let (u, v) = (x + 0.5, z + 0.5);
    q[0] * (1.0 - u) * (1.0 - v) + q[1] * u * (1.0 - v) + q[2] * u * v + q[3] * (1.0 - u) * v
}

/// Builds the whole island as one mesh.
fn build_mesh(terrain: &Terrain, blocks: &Blocks) -> Mesh {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for z in 0..CELLS {
        for x in 0..CELLS {
            let ids = [
                corner_index(x, z),
                corner_index(x + 1, z),
                corner_index(x + 1, z + 1),
                corner_index(x, z + 1),
            ];
            let quad = ids.map(|i| terrain.corners[i]);

            for level in 1..=MAX_LEVEL {
                let mask = ids
                    .iter()
                    .enumerate()
                    .filter(|&(_, &i)| terrain.heights[i] >= level)
                    .fold(0u8, |mask, (bit, _)| mask | 1 << bit);
                if mask == 0 {
                    continue;
                }
                let (shape, turns) = block_for_mask(mask);
                let block = &blocks.0[&shape];

                let start = positions.len() as u32;
                for (p, color) in block.positions.iter().zip(&block.colors) {
                    let p = (0..turns).fold(*p, |p, _| turn(p));
                    let ground = bilinear(quad, p.x, p.z);
                    // The bottom layer's cliffs reach down into the abyss (floating island).
                    let y = if level == 1 {
                        -ISLAND_DEPTH + p.y * (ISLAND_DEPTH + LAYER_HEIGHT)
                    } else {
                        (level as f32 - 1.0 + p.y) * LAYER_HEIGHT
                    };
                    positions.push([ground.x, y, ground.y]);
                    colors.push(*color);
                }
                indices.extend(block.indices.iter().map(|i| start + i));
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    // Low-poly look: every triangle gets its own flat normal.
    mesh.duplicate_vertices();
    mesh.compute_flat_normals();
    mesh
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(BlockFile(asset_server.load("models/terrain_blocks.glb")));
    // White base colour: the vertex colours from Blender (grass, rock) show through.
    commands.insert_resource(TerrainMaterial(materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        ..default()
    })));

    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(40.0, 35.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::default(),
        DistanceFog {
            color: ABYSS,
            falloff: FogFalloff::Linear {
                start: 60.0,
                end: 120.0,
            },
            ..default()
        },
    ));
    commands.spawn((
        HelpText,
        Text::new(""),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
}

/// Waits for the glTF file, then copies each block's vertices out of it.
fn load_blocks(
    mut commands: Commands,
    file: Res<BlockFile>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
) {
    let Some(gltf) = gltfs.get(&file.0) else {
        return;
    };
    let mut blocks = HashMap::new();
    for (name, handle) in &gltf.named_meshes {
        let Some(shape) = name
            .strip_prefix("block_")
            .and_then(|n| n.parse::<u8>().ok())
        else {
            continue;
        };
        let Some(mesh) = gltf_meshes
            .get(handle)
            .and_then(|m| m.primitives.first())
            .and_then(|p| meshes.get(&p.mesh))
        else {
            return; // not loaded yet, try again next frame
        };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("block_{shape} has no positions");
        };
        let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(colors)) => colors.clone(),
            _ => vec![[1.0, 0.0, 1.0, 1.0]; positions.len()], // magenta = missing colours
        };
        let indices = match mesh.indices() {
            Some(indices) => indices.iter().map(|i| i as u32).collect(),
            None => (0..positions.len() as u32).collect(),
        };
        blocks.insert(
            shape,
            Block {
                positions: positions.iter().map(|p| Vec3::from_array(*p)).collect(),
                colors,
                indices,
            },
        );
    }
    for shape in [1, 3, 5, 7, 15] {
        assert!(
            blocks.contains_key(&shape),
            "terrain_blocks.glb has no block_{shape}"
        );
    }
    info!("loaded {} terrain blocks", blocks.len());
    commands.insert_resource(Blocks(blocks));
}

/// Rebuilds the island mesh whenever the terrain changes (or the blocks just finished loading).
fn rebuild_terrain(
    mut commands: Commands,
    terrain: Res<Terrain>,
    blocks: Res<Blocks>,
    material: Res<TerrainMaterial>,
    old: Query<Entity, With<TerrainMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut help: Query<&mut Text, With<HelpText>>,
) {
    if !terrain.is_changed() && !blocks.is_added() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    commands.spawn((
        TerrainMesh,
        Mesh3d(meshes.add(build_mesh(&terrain, &blocks))),
        MeshMaterial3d(material.0.clone()),
    ));
    for mut text in &mut help {
        text.0 = format!(
            "seed {}\nR: new seed   G: grid   Left/Right: orbit   wheel: zoom",
            terrain.seed
        );
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut wheel: MessageReader<MouseWheel>,
    mut terrain: ResMut<Terrain>,
    mut show_grid: ResMut<ShowGrid>,
    mut orbit: ResMut<Orbit>,
) {
    if keys.just_pressed(KeyCode::KeyR) {
        *terrain = generate(terrain.seed + 1);
    }
    if keys.just_pressed(KeyCode::KeyG) {
        show_grid.0 = !show_grid.0;
    }
    let turn = keys.pressed(KeyCode::ArrowRight) as i32 - keys.pressed(KeyCode::ArrowLeft) as i32;
    orbit.yaw += turn as f32 * time.delta_secs();
    for event in wheel.read() {
        orbit.distance = (orbit.distance - event.y * 3.0).clamp(15.0, 120.0);
    }
}

fn update_camera(orbit: Res<Orbit>, mut camera: Query<&mut Transform, With<Camera3d>>) {
    let pitch = 50f32.to_radians();
    let offset = Vec3::new(
        orbit.yaw.cos() * pitch.cos(),
        pitch.sin(),
        orbit.yaw.sin() * pitch.cos(),
    ) * orbit.distance;
    for mut transform in &mut camera {
        *transform = Transform::from_translation(offset).looking_at(Vec3::ZERO, Vec3::Y);
    }
}

/// Draws the distorted grid (lines between corners) slightly above the ground.
fn draw_grid(show: Res<ShowGrid>, terrain: Res<Terrain>, mut gizmos: Gizmos) {
    if !show.0 {
        return;
    }
    let point = |x: usize, z: usize| {
        let i = corner_index(x, z);
        let p = terrain.corners[i];
        Vec3::new(p.x, terrain.heights[i] as f32 * LAYER_HEIGHT + 0.05, p.y)
    };
    for z in 0..=CELLS {
        for x in 0..=CELLS {
            if x < CELLS {
                gizmos.line(
                    point(x, z),
                    point(x + 1, z),
                    Color::srgba(1.0, 1.0, 1.0, 0.6),
                );
            }
            if z < CELLS {
                gizmos.line(
                    point(x, z),
                    point(x, z + 1),
                    Color::srgba(1.0, 1.0, 1.0, 0.6),
                );
            }
        }
    }
}

fn screenshot_and_quit(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    match *frame {
        120 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        180 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mask_has_a_block() {
        for mask in 1..16u8 {
            let (shape, turns) = block_for_mask(mask);
            let rotated = ((shape << turns) | (shape >> (4 - turns))) & 0b1111;
            assert_eq!(rotated, mask);
        }
    }

    #[test]
    fn turning_moves_each_corner_to_the_next() {
        let corners = [
            Vec3::new(-0.5, 0.0, -0.5),
            Vec3::new(0.5, 0.0, -0.5),
            Vec3::new(0.5, 0.0, 0.5),
            Vec3::new(-0.5, 0.0, 0.5),
        ];
        for i in 0..4 {
            assert!(turn(corners[i]).distance(corners[(i + 1) % 4]) < 1e-6);
        }
    }

    #[test]
    fn island_edges_are_abyss() {
        let terrain = generate(7);
        assert!(terrain.heights[corner_index(0, 0)] == 0);
        assert!(
            terrain.heights.iter().any(|&h| h > 0),
            "there is some ground"
        );
    }
}
