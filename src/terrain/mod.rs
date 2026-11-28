//! Terrain meshing: turns the `FloorGrid` into the 3D floating island.
//!
//! The floor is a grid of points (heights + terrain kinds, from `world_gen`). Between every four
//! points is a quad, and every quad gets Blender blocks picked by marching squares and bent into
//! its irregular shape (the "dual grid" from Townscaper / Bad North). Wave function collapse picks
//! block variants and props, for looks only. The result is merged into chunk meshes.
//!
//! How the pieces fit together:
//! - `blocks`: the block set (Blender file → triangles we can bend), and procedural stand-ins.
//! - `layout`: what each point and quad means for the mesher (solid at which layer, liquid...).
//! - `wfc` + `variety`: the wave function collapse solver and the terrain's rules for it.
//! - `style`: per-biome rule sets (`BiomeDef::terrain_style`): variants, props, WFC rules.
//! - `mesher`: builds the triangles, chunk by chunk.
//! - `look`: biome colours, liquid, fog, ambient light, light props.
//! - `check`: compares the drawn ground with `FloorGrid::ground_height` (tests + debug overlay).
//! - this file: the Bevy side (load block sets, rebuild on `FloorGenerated`, spawn chunks).
//!
//! **For other modules:** every chunk is an entity with `TerrainChunk` (its points, for fog of
//! war: toggle its `Visibility`) and children with `TerrainPart` (ground meshes are what you
//! click on). When points change later (a door opened, a secret found), change the `FloorGrid`
//! resource: the chunks around the changed points are rebuilt automatically.

pub mod api;
mod blocks;
mod check;
mod layout;
mod look;
mod mesher;
mod structures;
mod style;
mod variety;
mod wfc;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::gltf::{Gltf, GltfMesh};
use bevy::light::NotShadowCaster;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use api::{TerrainChunk, TerrainPart};

pub use check::{CheckSummary, Expected, HeightSample};
pub use look::BiomeLook;

use blocks::{BlockMesh, BlockSet};
use layout::Layout;
use mesher::{Chunk, build_chunks, chunk_of};
use variety::Choices;

use crate::core::biomes::{BiomeDef, LayoutRules};
use crate::core::grid::{FloorGrid, PointId, Terrain};
use crate::core::messages::FloorGenerated;
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::world_gen::api::FloorLayout;

/// The block set for floors without a biome (the hub) or whose biome names none.
pub const DEFAULT_BLOCK_SET: &str = "models/terrain_blocks.glb";
/// The terrain style for floors without a biome (the hub).
pub const HUB_STYLE: &str = "ruins";

/// Light emitted by a torch or crystal prop, in lumens.
const PROP_LIGHT_INTENSITY: f32 = 60_000.0;
/// How far a prop light reaches, in meters.
const PROP_LIGHT_RANGE: f32 = 12.0;
/// Distance fog (only added to cameras that don't have any yet): the island stays clear, what's
/// far below fades into the abyss colour.
const FOG_START: f32 = 150.0;
const FOG_END: f32 = 350.0;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BlockSets>()
            .init_resource::<PendingFloor>()
            .init_resource::<TerrainDebug>()
            .add_systems(
                Update,
                (
                    queue_rebuild,
                    load_block_sets,
                    rebuild_floor,
                    refresh_changed_points,
                    apply_look,
                    update_height_check,
                    draw_height_check,
                )
                    .chain()
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(OnExit(AppState::InRun), forget_floor);
        structures::build(app);
    }
}

// ---------------------------------------------------------------------------------------------
// Public components and resources
// ---------------------------------------------------------------------------------------------

/// Debug options. Turn on `height_check` to compare the drawn ground with
/// `FloorGrid::ground_height` (gizmos: green = matches, red = off; the summary is logged).
#[derive(Resource, Debug, Default)]
pub struct TerrainDebug {
    pub height_check: bool,
    /// Use this terrain style instead of the biome's (`"ruins"`, `"ice_caves"`, `"arena"`;
    /// unknown names fall back to a plain style). Takes effect on the next rebuild.
    pub style_override: Option<String>,
    /// Use this prop density instead of the biome's `layout.props`. Next rebuild.
    pub prop_density_override: Option<f32>,
    /// Results of the last check (when `height_check` is on).
    pub summary: Option<CheckSummary>,
    samples: Vec<HeightSample>,
    stale: bool,
}

// ---------------------------------------------------------------------------------------------
// Private resources
// ---------------------------------------------------------------------------------------------

/// Block sets by asset path: loading, or ready to use.
#[derive(Resource, Default)]
struct BlockSets(HashMap<String, BlockSetState>);

enum BlockSetState {
    Loading(Handle<Gltf>),
    Ready(Arc<BlockSet>),
}

/// A floor waiting to be built (set by `FloorGenerated`).
#[derive(Resource, Default)]
struct PendingFloor(Option<u32>);

/// What's currently built, so changed points can be rebuilt chunk by chunk.
#[derive(Resource)]
struct BuiltTerrain {
    depth: u32,
    blocks: Arc<BlockSet>,
    look: BiomeLook,
    choices: Choices,
    /// Height and terrain of every point when it was built.
    snapshot: Vec<(u8, Terrain)>,
    chunks: HashMap<IVec2, Entity>,
    materials: TerrainMaterials,
}

#[derive(Clone)]
struct TerrainMaterials {
    ground: Handle<StandardMaterial>,
    liquid: Handle<StandardMaterial>,
    props: Handle<StandardMaterial>,
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

/// `FloorGenerated` → remember to build that floor (as soon as its block set is loaded).
fn queue_rebuild(mut floors: MessageReader<FloorGenerated>, mut pending: ResMut<PendingFloor>) {
    if let Some(floor) = floors.read().last() {
        pending.0 = Some(floor.depth);
    }
}

/// The biome of floor `depth`, from the run's tower plan (`None` for the hub).
fn biome_of<'a>(
    depth: u32,
    run: Option<&RunState>,
    biomes: &'a Registry<BiomeDef>,
) -> Option<&'a BiomeDef> {
    let id = run?.plan.floor(depth)?.biome?;
    biomes.get(id)
}

fn block_set_path(biome: Option<&BiomeDef>) -> &'static str {
    match biome {
        Some(def) if !def.block_set.is_empty() => def.block_set,
        _ => DEFAULT_BLOCK_SET,
    }
}

/// Starts loading the pending floor's block set, and turns loaded glTF files into `BlockSet`s.
///
/// Asset loading in Bevy is asynchronous: `AssetServer::load` returns a handle at once and the
/// file arrives some frames later, so we check every frame until it's there.
#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
fn load_block_sets(
    pending: Res<PendingFloor>,
    run: Option<Res<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    mut sets: ResMut<BlockSets>,
) {
    if let Some(depth) = pending.0 {
        let path = block_set_path(biome_of(depth, run.as_deref(), &biomes));
        sets.0.entry(path.to_string()).or_insert_with(|| {
            info!("loading terrain block set {path}");
            BlockSetState::Loading(asset_server.load(path))
        });
    }

    for (path, state) in sets.0.iter_mut() {
        let BlockSetState::Loading(handle) = state else {
            continue;
        };
        let handle = handle.clone();
        if asset_server.load_state(&handle).is_failed() {
            warn!("could not load terrain block set {path}; using plain procedural blocks");
            *state = BlockSetState::Ready(Arc::new(BlockSet::procedural()));
            continue;
        }
        if !asset_server.is_loaded_with_dependencies(&handle) {
            continue;
        }
        let Some(gltf) = gltfs.get(&handle) else {
            continue;
        };
        let named = gltf.named_meshes.iter().filter_map(|(name, handle)| {
            let mesh = gltf_meshes.get(handle)?;
            Some((name.to_string(), copy_mesh(mesh, &meshes)))
        });
        let (set, missing) = BlockSet::from_named_meshes(named);
        if !missing.is_empty() {
            warn!("terrain block set {path} has no {missing:?}; using plain stand-ins");
        }
        *state = BlockSetState::Ready(Arc::new(set));
    }
}

/// Copies the triangles of a glTF mesh (all its primitives) into a `BlockMesh`.
fn copy_mesh(gltf_mesh: &GltfMesh, meshes: &Assets<Mesh>) -> BlockMesh {
    let mut block = BlockMesh::default();
    for primitive in &gltf_mesh.primitives {
        let Some(mesh) = meshes.get(&primitive.mesh) else {
            continue;
        };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            continue;
        };
        let start = block.positions.len() as u32;
        block
            .positions
            .extend(positions.iter().map(|p| Vec3::from_array(*p)));
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(colors)) => block.colors.extend(colors),
            // Bevy's glTF loader turns all colour formats into Float32x4; no colours = white.
            _ => block.colors.extend(vec![[1.0; 4]; positions.len()]),
        }
        match mesh.indices() {
            Some(indices) => block
                .indices
                .extend(indices.iter().map(|i| start + i as u32)),
            None => block.indices.extend(start..start + positions.len() as u32),
        }
    }
    block
}

/// Builds the pending floor once its `FloorGrid` and block set are ready.
#[allow(clippy::too_many_arguments)]
fn rebuild_floor(
    mut commands: Commands,
    mut pending: ResMut<PendingFloor>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    run_rng: Option<Res<RunRng>>,
    biomes: Res<Registry<BiomeDef>>,
    sets: Res<BlockSets>,
    built: Option<Res<BuiltTerrain>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut debug: ResMut<TerrainDebug>,
    floor_layout: Option<Res<FloorLayout>>,
) {
    let (Some(depth), Some(grid)) = (pending.0, grid) else {
        return;
    };
    if grid.depth != depth {
        return; // the grid for this floor isn't in place yet
    }
    let biome = biome_of(depth, run.as_deref(), &biomes);
    let Some(BlockSetState::Ready(blocks)) = sets.0.get(block_set_path(biome)) else {
        return; // still loading
    };
    pending.0 = None;
    let started = Instant::now();

    // Despawn the previous floor's terrain.
    if let Some(built) = built {
        for &entity in built.chunks.values() {
            commands.entity(entity).despawn();
        }
    }

    let look = BiomeLook::for_biome(biome);
    let layout = Layout::new(&grid);
    let rng_source = run_rng.as_deref().copied().unwrap_or(RunRng::new(0));
    let mut rng = rng_source.for_floor(depth, "terrain");
    let style_name = debug
        .style_override
        .as_deref()
        .or(biome.map(|b| b.terrain_style))
        .unwrap_or(HUB_STYLE);
    let style = style::named(style_name).unwrap_or_else(|| {
        warn!("unknown terrain style {style_name:?}; using the plain style");
        &style::PLAIN
    });
    let density = debug
        .prop_density_override
        .or(biome.map(|b| b.layout.props))
        .unwrap_or(LayoutRules::DEFAULT.props);
    let mut choices = variety::choose(&grid, &layout, blocks, style, density, &mut rng);
    if let Some(floor_layout) = &floor_layout {
        structures::clear_indoor_decor(&grid, floor_layout, &mut choices);
    }
    let chunks = build_chunks(&grid, &layout, blocks, &choices, &look, None);

    let materials = make_materials(&look, &mut materials);
    let triangles: usize = chunks
        .values()
        .map(|c| {
            (c.ground.positions.len() + c.liquid.positions.len() + c.props.positions.len()) / 3
        })
        .sum();
    let count = chunks.len();
    let spawned = chunks
        .into_iter()
        .map(|(key, chunk)| {
            let entity = spawn_chunk(&mut commands, &mut meshes, &materials, &look, key, chunk);
            (key, entity)
        })
        .collect();

    info!(
        "terrain for floor {depth} ({}, style {}, props {density}): {count} chunks, \
         {triangles} triangles, {:.0} ms",
        biome.map_or("hub", |b| b.name),
        style.name,
        started.elapsed().as_secs_f32() * 1000.0
    );
    commands.insert_resource(look.clone());
    commands.insert_resource(BuiltTerrain {
        depth,
        blocks: blocks.clone(),
        look,
        choices,
        snapshot: snapshot(&grid),
        chunks: spawned,
        materials,
    });
    debug.stale = true;
}

fn snapshot(grid: &FloorGrid) -> Vec<(u8, Terrain)> {
    grid.points.iter().map(|p| (p.height, p.terrain)).collect()
}

fn make_materials(look: &BiomeLook, materials: &mut Assets<StandardMaterial>) -> TerrainMaterials {
    // White base colour: the vertex colours (already painted with the biome's colours) show.
    let ground = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        ..default()
    });
    // Liquids are see-through where the palette's liquid colours say so (alpha < 1: the vertex
    // colours' alpha multiplies the material's), so the bed of shallow liquid shows.
    let palette = &look.palette;
    let liquid = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.15,
        reflectance: 0.6,
        emissive: palette.deep_liquid.to_linear() * palette.liquid_glow,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let props = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        ..default()
    });
    TerrainMaterials {
        ground,
        liquid,
        props,
    }
}

/// Spawns one chunk: a parent with `TerrainChunk`, and a child per mesh and light.
///
/// Children inherit their parent's `Visibility`, so hiding the parent hides the whole chunk.
fn spawn_chunk(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &TerrainMaterials,
    look: &BiomeLook,
    key: IVec2,
    chunk: Chunk,
) -> Entity {
    let Chunk {
        points,
        ground,
        liquid,
        props,
        lights,
    } = chunk;
    let mut parent = commands.spawn((
        Name::new(format!("Terrain chunk {key}")),
        TerrainChunk { key, points },
        Transform::default(),
        Visibility::default(),
        DespawnOnExit(AppState::InRun),
    ));
    parent.with_children(|children| {
        for (part, data, material) in [
            (TerrainPart::Ground, ground, &materials.ground),
            (TerrainPart::Liquid, liquid, &materials.liquid),
            (TerrainPart::Props, props, &materials.props),
        ] {
            if data.is_empty() {
                continue;
            }
            let mut entity = children.spawn((
                part,
                Mesh3d(meshes.add(data.into_mesh())),
                MeshMaterial3d(material.clone()),
            ));
            if part == TerrainPart::Liquid {
                entity.insert(NotShadowCaster);
            }
        }
        for pos in lights {
            children.spawn((
                PointLight {
                    color: look.palette.light,
                    intensity: PROP_LIGHT_INTENSITY,
                    range: PROP_LIGHT_RANGE,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(pos),
            ));
        }
    });
    parent.id()
}

/// When points change after the floor was built (a door opened, a secret found), rebuilds only
/// the chunks around them.
#[allow(clippy::too_many_arguments)]
fn refresh_changed_points(
    mut commands: Commands,
    pending: Res<PendingFloor>,
    grid: Option<Res<FloorGrid>>,
    built: Option<ResMut<BuiltTerrain>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut debug: ResMut<TerrainDebug>,
) {
    let (Some(grid), Some(mut built)) = (grid, built) else {
        return;
    };
    // `is_changed` is Bevy's change detection: true if the resource was mutably accessed
    // since this system last ran.
    if pending.0.is_some() || !grid.is_changed() || built.depth != grid.depth {
        return;
    }
    let now = snapshot(&grid);
    if now.len() != built.snapshot.len() {
        return; // a different floor; `FloorGenerated` will rebuild everything
    }
    let changed: Vec<PointId> = grid
        .ids()
        .filter(|id| now[id.index()] != built.snapshot[id.index()])
        .collect();
    if changed.is_empty() {
        return;
    }

    // A point affects the quads around it and, through its neighbours (bridges look at
    // neighbouring liquids, walls join their neighbours), the quads around those too.
    let layout = Layout::new(&grid);
    let mut dirty: HashSet<IVec2> = HashSet::new();
    for &id in &changed {
        for &p in std::iter::once(&id).chain(&grid.neighbors[id.index()]) {
            dirty.insert(chunk_of(grid.point(p).pos));
            for &quad in &layout.point_quads[p.index()] {
                let corners = grid.quads[quad as usize].map(|c| grid.point(c).pos);
                dirty.insert(chunk_of(layout::bilinear(corners, 0.0, 0.0)));
            }
        }
    }

    let built = &mut *built;
    let chunks = build_chunks(
        &grid,
        &layout,
        &built.blocks,
        &built.choices,
        &built.look,
        Some(&dirty),
    );
    for key in &dirty {
        if let Some(entity) = built.chunks.remove(key) {
            commands.entity(entity).despawn();
        }
    }
    for (key, chunk) in chunks {
        let entity = spawn_chunk(
            &mut commands,
            &mut meshes,
            &built.materials,
            &built.look,
            key,
            chunk,
        );
        built.chunks.insert(key, entity);
    }
    built.snapshot = now;
    debug.stale = true;
    info!(
        "terrain: {} changed points, rebuilt {} chunks",
        changed.len(),
        dirty.len()
    );
}

/// Applies the biome look from its palette: background (the sky, i.e. the abyss) colour, ambient
/// light, the sun's colour and strength, and fog on every 3D camera (also cameras and suns
/// spawned later). Cameras that already have `DistanceFog` keep their distances, only the colour
/// changes.
#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
fn apply_look(
    mut commands: Commands,
    look: Option<Res<BiomeLook>>,
    clear: Option<ResMut<ClearColor>>,
    ambient: Option<ResMut<GlobalAmbientLight>>,
    mut cameras: Query<(Entity, Option<&mut DistanceFog>), With<Camera3d>>,
    new_cameras: Query<(), Added<Camera3d>>,
    mut suns: Query<&mut DirectionalLight>,
) {
    let Some(look) = look else {
        return;
    };
    // `Mut::is_added`: change detection without a second (conflicting) query on the same
    // component. Looking doesn't count as a change; only writing through it does.
    let new_sun = suns.iter_mut().any(|sun| sun.is_added());
    if !look.is_changed() && new_cameras.is_empty() && !new_sun {
        return;
    }
    let palette = &look.palette;
    if let Some(mut clear) = clear {
        clear.0 = palette.sky;
    }
    if let Some(mut ambient) = ambient {
        ambient.color = palette.ambient;
        ambient.brightness = palette.ambient_brightness;
    }
    for mut sun in &mut suns {
        sun.color = palette.sun;
        sun.illuminance = palette.sun_illuminance;
    }
    for (entity, fog) in &mut cameras {
        match fog {
            Some(mut fog) => fog.color = palette.sky,
            None => {
                commands.entity(entity).insert(DistanceFog {
                    color: palette.sky,
                    falloff: FogFalloff::Linear {
                        start: FOG_START,
                        end: FOG_END,
                    },
                    ..default()
                });
            }
        }
    }
}

/// When the height check is on and the terrain changed: compare the drawn ground with
/// `FloorGrid::ground_height` and log the result.
fn update_height_check(
    mut debug: ResMut<TerrainDebug>,
    grid: Option<Res<FloorGrid>>,
    parts: Query<(&TerrainPart, &Mesh3d)>,
    meshes: Res<Assets<Mesh>>,
) {
    if !debug.height_check {
        debug.stale = true; // recheck when turned on again
        return;
    }
    let Some(grid) = grid else {
        return;
    };
    if !debug.stale {
        return;
    }
    let triangles = |wanted: TerrainPart| {
        let mut all: Vec<[Vec3; 3]> = Vec::new();
        for (part, mesh) in &parts {
            let Some(VertexAttributeValues::Float32x3(positions)) = meshes
                .get(&mesh.0)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            else {
                continue;
            };
            if *part == wanted {
                all.extend(
                    positions
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|t| t.map(Vec3::from_array)),
                );
            }
        }
        all
    };
    let ground = check::SurfaceProbe::new(triangles(TerrainPart::Ground));
    let liquid = check::SurfaceProbe::new(triangles(TerrainPart::Liquid));
    let samples = check::compare(&grid, &Layout::new(&grid), &ground, &liquid);
    let summary = check::summarize(&samples);
    info!(
        "terrain height check: {} samples, {} off by more than {} m (largest error {:.3} m)",
        summary.samples,
        summary.failures,
        check::TOLERANCE,
        summary.max_error
    );
    for sample in samples.iter().filter(|s| !s.ok()).take(5) {
        info!(
            "  off at {}: expected {:?}, drawn {:?}",
            sample.pos, sample.expected, sample.drawn
        );
    }
    debug.samples = samples;
    debug.summary = Some(summary);
    debug.stale = false;
}

/// Draws the height check: a short green tick where the drawn ground matches, a red line from
/// where the ground should be to where it is drawn where it doesn't.
fn draw_height_check(debug: Res<TerrainDebug>, mut gizmos: Gizmos) {
    if !debug.height_check {
        return;
    }
    let green = Color::srgb(0.2, 1.0, 0.3);
    let red = Color::srgb(1.0, 0.1, 0.1);
    for (i, sample) in debug.samples.iter().enumerate() {
        let expected = match sample.expected {
            Expected::Ground(y) | Expected::Liquid(y) => Some(y),
            Expected::Nothing => None,
        };
        let at = |y: f32| Vec3::new(sample.pos.x, y, sample.pos.y);
        if sample.ok() {
            // Every 4th one is plenty to see the pattern on a big floor.
            if let Some(y) = expected.filter(|_| i % 4 == 0) {
                gizmos.line(at(y), at(y + 0.25), green);
            }
            continue;
        }
        let y = expected.or(sample.drawn).unwrap_or(0.0);
        let drawn = sample.drawn.unwrap_or(y - 1.0);
        gizmos.line(at(y + 0.5), at(drawn), red);
        gizmos.cross(at(y), 0.2, red);
    }
}

/// Leaving the run: chunks despawn by themselves (`DespawnOnExit`); forget about them.
fn forget_floor(mut commands: Commands, mut pending: ResMut<PendingFloor>) {
    commands.remove_resource::<BuiltTerrain>();
    pending.0 = None;
}
