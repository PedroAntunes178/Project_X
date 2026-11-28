//! The fog of war's look: a bank of soft, drifting low-poly clouds over unexplored land.
//!
//! `fog` decides how much each point is covered (`FogCover`: 0 clear, 1 fully covered, mist in
//! between). This file draws it, in two layers:
//!
//! 1. **Puffs**: big KayKit cloud models, scattered over each area. Their *density* and
//!    *opacity* follow the cover: at the fog's edge (the mist) fewer stand and they are
//!    see-through, so the terrain shows between and through them; further in they all stand,
//!    opaque, overlapping into one bank. Each puff also fades out towards its outline
//!    (`CloudMaterial`, `cloud.wesl`), so no cloud ends in a hard edge. They drift and bob a
//!    little. All puffs share two meshes and a few materials (one per `PUFF_OPACITY` step),
//!    which Bevy draws as instances.
//! 2. **The base**: under the dense part of the bank (*solid* cover, see `solidity`), an opaque
//!    sheet of cloud colour, so no gap between puffs can ever show what must stay hidden
//!    (secret rooms, anything a few points from explored ground). It is split into square
//!    *areas* (`AREA_SIZE`) with one mesh each. It lies low (`BASE_HEIGHT`), under the puffs,
//!    so through a gap it just looks like more cloud. Its edges hang **curtains**, so nobody
//!    can look under it from the side: short ones inside the island, and long ones at the
//!    island's edge that fade from the cloud colour into the sky, so the bank dissolves into
//!    the abyss and the island's outline still reads.
//!
//! **Animation:** the cover each point is *drawn* with follows `FogCover` through a
//! `SecondOrder` spring (`FADE`, about half a second). When ground gets explored, its base fades
//! and sinks and its puffs shrink away one by one, instead of popping. Only the areas whose
//! points are still moving get their mesh rebuilt, so a quiet floor costs nothing and even the
//! Cartographer's Scroll (every point at once) only rebuilds each area for about half a second.
//!
//! **Clicks** pass through all of it: like the old shroud, every cloud entity carries an empty
//! `SimplifiedMesh`, which the player's click ray-cast uses instead of the real mesh.
//!
//! The puffs' placement and motion are cosmetic: they come from a small hash of their position
//! (`hash01`), never from `RunRng`, so the clouds can't change a tower.

use std::f32::consts::TAU;
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::asset::embedded_asset;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::picking::mesh_picking::ray_cast::SimplifiedMesh;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::content::biomes::{CLOUD_BIG, CLOUD_SMALL, HUB_PALETTE};
use crate::core::biomes::{BiomeDef, Palette};
use crate::core::grid::{FloorGrid, LAYER_HEIGHT, POINT_SPACING, PointId, Terrain};
use crate::core::models::ModelDef;
use crate::core::motion::{MotionParams, SecondOrder, sanitize_dt};
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};

use super::fog::{FogCover, MIST};
use super::raster::quarter;

/// Height of the puffs' layer above the ground, in meters: over wall props, pillars and most
/// trees.
pub const CLOUD_TOP: f32 = 2.8;
/// Height of the base above a fully covered point's ground, in meters: low, under the puffs'
/// bottoms, so it's only ever seen through a gap between them, as more cloud.
pub const BASE_HEIGHT: f32 = 1.5;
/// Height of the base above the ground where the cover is 0 (where it would meet explored
/// ground; the base is only drawn where the cover is nearly full, see `AlphaMode::Mask`).
pub const MIST_FLOOR: f32 = 0.5;
/// How far below the ground the curtains inside the island reach: they only need to close the
/// gap under the base's edge.
pub const INNER_CURTAIN_DEPTH: f32 = 1.0;
/// World height the curtains reach down to: below the island, so its cliffs are covered too.
pub const CLOUD_BOTTOM: f32 = -16.0;
/// How far below the sheet the curtains fade into the sky colour, in meters.
pub const CURTAIN_FADE: f32 = 6.0;
/// Side of the square areas the sheet is split into, in meters (about 6 × 6 points).
pub const AREA_SIZE: f32 = 12.0;
/// One puff per cell of this size (meters), jittered, where the cell holds land.
pub const PUFF_SPACING: f32 = 2.6;

/// How dense the puffs are over a point with this cover, from 0 (none) to 1 (all of them):
/// sparse in the mist at the fog's edge, so the ground shows between them, dense further in.
pub fn puff_density(cover: f32) -> f32 {
    cover.clamp(0.0, 1.0).powf(0.8)
}

/// The opacities puffs are drawn with, from the fog's edge to deep inside. Each step is one
/// shared material (Bevy draws everything with the same mesh and material as instances, so a
/// few steps cost far less than one material per puff). The last one is fully opaque.
pub const PUFF_OPACITY: [f32; 5] = [0.3, 0.45, 0.6, 0.8, 1.0];

/// Which `PUFF_OPACITY` step a puff over a point with this cover uses: see-through at the
/// fog's edge, so the ground shows a little through the clouds, opaque deeper in.
pub fn puff_opacity_step(cover: f32) -> usize {
    let first = MIST[0];
    let t = ((cover - first) / (1.0 - first)).clamp(0.0, 1.0);
    let opacity = PUFF_OPACITY[0] + (1.0 - PUFF_OPACITY[0]) * t;
    // The nearest step (the list is short, so a plain search is fine).
    (0..PUFF_OPACITY.len())
        .min_by(|&a, &b| {
            let da = (PUFF_OPACITY[a] - opacity).abs();
            let db = (PUFF_OPACITY[b] - opacity).abs();
            da.total_cmp(&db)
        })
        .unwrap_or(PUFF_OPACITY.len() - 1)
}

/// How big a puff is drawn, from 0 to 1. Each puff has its own `threshold`: it appears once the
/// density passes it, growing over a short range, so as the fog thins puffs leave one by one.
pub fn puff_amount(cover: f32, threshold: f32) -> f32 {
    let t = ((puff_density(cover) - threshold) / 0.15).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t) // smoothstep: eases in and out
}

/// How wide each puff's soft outline is (see `cloud.wesl`): the fraction of turning away from
/// the camera over which it fades out. Bigger = softer, more see-through puffs.
pub const EDGE_SOFTNESS: f32 = 0.6;

/// The puffs' material: Bevy's `StandardMaterial` (lit, coloured, see-through) extended with
/// our own fragment shader, `cloud.wesl`, which fades each puff out towards its outline.
/// `ExtendedMaterial` keeps everything the standard material does and lets a small shader
/// change its inputs (here the opacity) before the usual lighting runs.
pub type CloudMaterial = ExtendedMaterial<StandardMaterial, SoftEdges>;

/// Our part of `CloudMaterial`: the settings `cloud.wesl` reads. `AsBindGroup` sends the fields
/// marked `#[uniform]` to the GPU; binding 100 keeps clear of the standard material's (0-99).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct SoftEdges {
    #[uniform(100)]
    pub softness: f32,
}

/// Where `cloud.wesl` is: compiled into the game binary (`embedded_asset!`), so it needs no
/// file in `assets/`.
const CLOUD_SHADER: &str = "embedded://project_x/map/cloud.wesl";

impl MaterialExtension for SoftEdges {
    fn fragment_shader() -> ShaderRef {
        CLOUD_SHADER.into()
    }
}

/// Registers `CloudMaterial` and its shader, when the app renders (tests don't).
pub(super) fn add_cloud_material(app: &mut App) {
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    embedded_asset!(app, "cloud.wesl");
    app.add_plugins(MaterialPlugin::<CloudMaterial>::default());
}

/// The puffs are squashed a little, so they read as one low bank rather than balls.
const PUFF_SHAPE: Vec3 = Vec3::new(1.0, 0.7, 1.0);
/// How the drawn cover follows the real one: smooth, no overshoot, settled in about 0.5 s.
pub const FADE: MotionParams = MotionParams::new(1.6, 1.0, 0.0);
/// Vertices fainter than this don't need drawing.
const INVISIBLE: f32 = 0.004;

/// How *solid* a cover is drawn, from 0 to 1: mist (up to `MIST`'s last step) is see-through
/// with no puffs; from there to full cover the sheet turns opaque, the curtains appear and the
/// puffs grow to full size.
pub fn solidity(cover: f32) -> f32 {
    let from = MIST[MIST.len() - 1];
    ((cover - from) / (1.0 - from)).clamp(0.0, 1.0)
}

/// The clouds' colours, linear (vertex colours are linear).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudColors {
    pub cloud: LinearRgba,
    pub sky: LinearRgba,
}

impl CloudColors {
    pub fn from_palette(palette: &Palette) -> Self {
        Self {
            cloud: palette.cloud.to_linear(),
            sky: palette.sky.to_linear(),
        }
    }
}

/// The key of the area a world position (x, z) belongs to.
pub fn area_key(at: Vec2) -> IVec2 {
    (at / AREA_SIZE).floor().as_ivec2()
}

/// A cheap, repeatable "random" number in `0..1` from a few integers (cosmetic only).
pub fn hash01(a: i32, b: i32, salt: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1)
        ^ (b as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// The sheet's cover and height at one vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    cover: f32,
    height: f32,
}

/// Builds the mesh of one area: the sheet over `quads` (indices into `grid.quads`) and its
/// curtains, from each point's drawn `cover`. `None` when nothing in the area is covered.
///
/// Like the map (`raster`), every quad is drawn as four *quarters*, one per corner: the patch of
/// the quad nearest that corner's point. A quarter's corner vertex takes its point's cover, the
/// two vertices halfway along its edges the average of the two points, the vertex in the middle
/// of the quad the average of the four. Neighbouring quarters share those values, so the sheet
/// is one smooth surface.
pub fn area_mesh(
    grid: &FloorGrid,
    quads: &[u32],
    cover: &[f32],
    colors: CloudColors,
) -> Option<Mesh> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut vertex_colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    let void = |i: usize| grid.points[i].terrain == Terrain::Void;
    let sample_of = |i: usize| Sample {
        cover: cover[i],
        height: grid.points[i].height as f32 * LAYER_HEIGHT
            + MIST_FLOOR
            + (BASE_HEIGHT - MIST_FLOOR) * cover[i],
    };
    // The average of some points' samples, leaving out the abyss (`None` if all are abyss).
    let average = |points: &[usize]| {
        let solid: Vec<Sample> = points
            .iter()
            .filter(|&&i| !void(i))
            .map(|&i| sample_of(i))
            .collect();
        (!solid.is_empty()).then(|| Sample {
            cover: solid.iter().map(|s| s.cover).sum::<f32>() / solid.len() as f32,
            height: solid.iter().map(|s| s.height).sum::<f32>() / solid.len() as f32,
        })
    };
    let cloud_with = |alpha: f32| {
        [
            colors.cloud.red,
            colors.cloud.green,
            colors.cloud.blue,
            alpha,
        ]
    };
    let sky_with = |alpha: f32| [colors.sky.red, colors.sky.green, colors.sky.blue, alpha];

    for &quad_index in quads {
        let quad = grid.quads[quad_index as usize];
        let corners = quad.map(|p| p.index());
        let solid: Vec<usize> = corners.iter().copied().filter(|&i| !void(i)).collect();
        if solid.is_empty() {
            continue;
        }
        // The terrain draws a little ground into an abyss point's quarter (the rounded inner
        // corner of three solid corners, waterfalls over the edge). Cover that quarter as much
        // as the least covered solid corner, at the highest one's height, so those bits don't
        // float alone next to the clouds.
        let edge = Sample {
            cover: solid.iter().map(|&i| cover[i]).fold(f32::MAX, f32::min),
            height: solid
                .iter()
                .map(|&i| sample_of(i).height)
                .fold(f32::MIN, f32::max),
        };
        let point_sample = |i: usize| if void(i) { edge } else { sample_of(i) };
        let mid_sample = |i: usize, j: usize| average(&[i, j]).unwrap_or(edge);
        let centre = average(&corners).unwrap_or(edge);
        // How solid each corner's quarter is drawn (abyss quarters: like the edge sample).
        let quarter_solidity = |corner: usize| solidity(point_sample(corners[corner]).cover);

        for corner in 0..4 {
            let i = corners[corner];
            let (next, previous) = (corners[(corner + 1) % 4], corners[(corner + 3) % 4]);
            let mut samples = [
                point_sample(i),
                mid_sample(i, next),
                centre,
                mid_sample(i, previous),
            ];
            // The sheet is only the opaque base under the dense bank: in the mist it's gone
            // (the sparse puffs are the mist), and it fades in as the cover becomes solid.
            for s in &mut samples {
                s.cover = solidity(s.cover);
            }
            if samples.iter().all(|s| s.cover < INVISIBLE) {
                continue;
            }
            // A solid quarter is opaque all over, so nothing shows through its edges.
            let solid_amount = quarter_solidity(corner);
            for s in &mut samples {
                s.cover += (1.0 - s.cover) * solid_amount;
            }
            let [c, next_mid, middle, previous_mid] = quarter(grid, quad, corner);
            let points = [c, next_mid, middle, previous_mid];
            let at = |p: Vec2, y: f32| [p.x, y, p.y];

            let start = positions.len() as u32;
            for (p, s) in points.iter().zip(&samples) {
                positions.push(at(*p, s.height));
                normals.push([0.0, 1.0, 0.0]);
                vertex_colors.push(cloud_with(s.cover));
            }
            indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);

            if solid_amount <= 0.0 {
                continue;
            }
            // Curtains along the quarter's edges, where the quarter next door is less solid
            // (or open): (edge start, edge end, their samples, the quarter on the other side).
            let inner = [
                (1, 2, Some((corner + 1) % 4)), // next_mid → centre: the next corner's quarter
                (2, 3, Some((corner + 3) % 4)), // centre → previous_mid: the previous corner's
            ];
            // An abyss quarter's outer edges border the abyss point's quarter in the
            // neighbouring quad, which may not be covered: always close them.
            let outer = [(0, 1, None), (3, 0, None)];
            let edges = inner.iter().chain(if void(i) { &outer[..] } else { &[] });
            for &(a, b, other) in edges {
                if other.is_some_and(|o| quarter_solidity(o) >= solid_amount) {
                    continue; // as solid next door: this side is hidden inside the bank
                }
                let (pa, pb) = (points[a], points[b]);
                // The curtain faces out of the bank: away from the middle of its quarter.
                let quarter_middle = points.iter().sum::<Vec2>() / 4.0;
                let mut normal = (pb - pa).perp().normalize_or_zero();
                if normal.dot((pa + pb) / 2.0 - quarter_middle) < 0.0 {
                    normal = -normal;
                }
                // Facing the abyss (the island's edge), the curtain fades from the cloud colour
                // into the sky within `CURTAIN_FADE` meters, so the bank dissolves into the dark.
                // Facing land, it's a short cloud-coloured skirt from the base down just below
                // the ground: enough that nobody can look under the base's edge.
                let faces_abyss = other.is_none_or(|o| void(corners[o]));
                let (top_a, top_b) = (samples[a].height, samples[b].height);
                let cloud = cloud_with(solid_amount);
                let rows: &[(f32, f32, [f32; 4])] = if faces_abyss {
                    let sky = sky_with(solid_amount);
                    &[
                        (top_a, top_b, cloud),
                        (top_a - CURTAIN_FADE, top_b - CURTAIN_FADE, sky),
                        (CLOUD_BOTTOM, CLOUD_BOTTOM, sky),
                    ]
                } else {
                    let depth = BASE_HEIGHT + INNER_CURTAIN_DEPTH;
                    &[(top_a, top_b, cloud), (top_a - depth, top_b - depth, cloud)]
                };
                for pair in rows.windows(2) {
                    let [(upper_a, upper_b, upper), (lower_a, lower_b, lower)] = [pair[0], pair[1]];
                    let start = positions.len() as u32;
                    positions.extend([
                        at(pa, lower_a),
                        at(pb, lower_b),
                        at(pb, upper_b),
                        at(pa, upper_a),
                    ]);
                    // Tilted up: lit almost like the top, so a curtain reads as the soft side
                    // of a cloud rather than a wall.
                    let soft = Vec3::new(normal.x * 0.5, 1.0, normal.y * 0.5).normalize();
                    normals.extend([soft.to_array(); 4]);
                    vertex_colors.extend([lower, lower, upper, upper]);
                    indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
                }
            }
        }
    }

    (!positions.is_empty()).then(|| {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vertex_colors)
        .with_inserted_indices(Indices::U32(indices))
    })
}

/// One puff's place, before it drifts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PuffSpot {
    /// The point it covers: it grows and shrinks with that point's cover.
    pub point: PointId,
    /// Its centre at rest.
    pub rest: Vec3,
    pub big: bool,
    /// Its full-size scale.
    pub size: f32,
    /// Its turn around the vertical axis (radians).
    pub yaw: f32,
    /// Where it is in its drift and bob cycle (0..1).
    pub phase: f32,
    /// The puff density at which it appears (see `puff_amount`).
    pub threshold: f32,
}

/// Where the puffs of one area go: one per `PUFF_SPACING` cell, jittered, over the land point
/// nearest to it (cells over the abyss get none), in a layer at the top of the sheet.
pub fn puff_spots(grid: &FloorGrid, area: IVec2) -> Vec<PuffSpot> {
    let cells = (AREA_SIZE / PUFF_SPACING).round() as i32;
    let origin = area.as_vec2() * AREA_SIZE;
    let mut spots = Vec::new();
    for cz in 0..cells {
        for cx in 0..cells {
            // The cell's number over the whole floor, so neighbouring areas don't repeat.
            let (gx, gz) = (area.x * cells + cx, area.y * cells + cz);
            let random = |salt: u32| hash01(gx, gz, salt.wrapping_add(grid.depth * 7919));
            let jitter = Vec2::new(random(1) - 0.5, random(2) - 0.5) * 0.8;
            let at = origin + (Vec2::new(cx as f32, cz as f32) + 0.5 + jitter) * PUFF_SPACING;
            let Some(point) = grid.nearest_point(Vec3::new(at.x, 0.0, at.y)) else {
                continue;
            };
            let p = grid.point(point);
            if p.terrain == Terrain::Void || p.pos.distance(at) > POINT_SPACING {
                continue;
            }
            let big = random(3) < 0.6;
            let size = if big {
                1.4 + 0.7 * random(4)
            } else {
                1.7 + 0.7 * random(4)
            };
            let ground = p.height as f32 * LAYER_HEIGHT;
            spots.push(PuffSpot {
                point,
                rest: Vec3::new(at.x, ground + CLOUD_TOP - 0.6 + 0.8 * random(5), at.y),
                big,
                size,
                yaw: random(6) * TAU,
                phase: random(7),
                // Up to 0.85, so every puff is full-size over fully covered ground.
                threshold: 0.85 * random(8),
            });
        }
    }
    spots
}

/// A puff's offset from its rest position at time `t`: a slow drift and a little bob.
pub fn drift(t: f32, phase: f32) -> Vec3 {
    let a = phase * TAU;
    Vec3::new(
        0.3 * (t * 0.21 + a).sin(),
        0.12 * (t * 0.55 + 2.0 * a).sin(),
        0.3 * (t * 0.17 + 1.3 * a).cos(),
    )
}

/// One area of the sheet.
#[derive(Debug)]
struct Area {
    entity: Entity,
    mesh: Handle<Mesh>,
    /// The quads it draws (indices into `FloorGrid::quads`).
    quads: Vec<u32>,
    /// Some of its points' drawn cover changed: rebuild the mesh.
    dirty: bool,
}

#[derive(Debug)]
struct Puff {
    entity: Entity,
    spot: PuffSpot,
    shown: bool,
    /// Its `PUFF_OPACITY` step (which material it uses).
    step: usize,
}

/// Meshes and materials shared by every cloud.
#[derive(Debug, Clone)]
struct CloudAssets {
    big: Handle<Mesh>,
    small: Handle<Mesh>,
    /// One per `PUFF_OPACITY` step.
    puff_materials: Vec<Handle<CloudMaterial>>,
    sheet_material: Handle<StandardMaterial>,
    /// An empty mesh: never hit by the click ray-cast (see the module docs).
    no_clicks: Handle<Mesh>,
}

/// The clouds of the current floor.
#[derive(Resource, Debug, Default)]
pub(super) struct Clouds {
    /// The floor they were built for.
    depth: Option<u32>,
    assets: Option<CloudAssets>,
    /// The cover each point is drawn with, following `FogCover`.
    drawn: Vec<SecondOrder<f32>>,
    areas: Vec<Area>,
    /// The areas that draw part of each point (indices into `areas`).
    point_areas: Vec<Vec<u32>>,
    puffs: Vec<Puff>,
    colors: Option<CloudColors>,
}

/// The palette of the floor at `depth` (the hub has no biome: `HUB_PALETTE`).
fn palette_of(depth: u32, run: Option<&RunState>, biomes: &Registry<BiomeDef>) -> Palette {
    run.and_then(|run| run.plan.floor(depth)?.biome)
        .and_then(|id| biomes.get(id))
        .map_or(HUB_PALETTE, |biome| biome.palette)
}

/// Builds the clouds of a new floor (or the first one) when `FogCover` moves to it: despawns
/// the old floor's, splits the floor into areas, places the puffs. They start at the floor's
/// current cover, without animating (a floor you come back to is shown as you left it).
#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
pub(super) fn build_clouds(
    mut commands: Commands,
    grid: Option<Res<FloorGrid>>,
    fog: Res<FogCover>,
    run: Option<Res<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    models: Res<Registry<ModelDef>>,
    asset_server: Res<AssetServer>,
    mut clouds: ResMut<Clouds>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    // Missing in apps that don't render (tests): no clouds there.
    cloud_materials: Option<ResMut<Assets<CloudMaterial>>>,
) {
    let (Some(grid), Some(mut cloud_materials)) = (grid, cloud_materials) else {
        return;
    };
    if fog.depth != Some(grid.depth) || clouds.depth == fog.depth {
        return;
    }
    let started = Instant::now();
    let clouds = clouds.as_mut();

    let assets = clouds
        .assets
        .get_or_insert_with(|| {
            // Only the cloud models' mesh: they are painted with the biome's colour instead of
            // their texture. `Primitive` is the label of one mesh part inside a glTF file.
            let load = |id| match models.get(id).and_then(|def: &ModelDef| def.gltf) {
                Some(path) => asset_server.load(
                    GltfAssetLabel::Primitive {
                        mesh: 0,
                        primitive: 0,
                    }
                    .from_asset(path),
                ),
                None => meshes.reserve_handle(),
            };
            let (big, small) = (load(CLOUD_BIG), load(CLOUD_SMALL));
            CloudAssets {
                big,
                small,
                puff_materials: PUFF_OPACITY
                    .iter()
                    .map(|&opacity| {
                        cloud_materials.add(CloudMaterial {
                            base: StandardMaterial {
                                // The colour comes from the palette (set per floor below).
                                base_color: Color::WHITE.with_alpha(opacity),
                                perceptual_roughness: 1.0,
                                reflectance: 0.1,
                                // Blend with what's behind: even the most opaque step fades
                                // out at its outline (the soft edges).
                                alpha_mode: AlphaMode::Blend,
                                ..default()
                            },
                            extension: SoftEdges {
                                softness: EDGE_SOFTNESS,
                            },
                        })
                    })
                    .collect(),
                sheet_material: materials.add(StandardMaterial {
                    base_color: Color::WHITE, // the colours are in the vertices
                    // Lit like the puffs, so sheet and puffs are one bank; matte, no shine.
                    perceptual_roughness: 1.0,
                    reflectance: 0.1,
                    // Mask: drawn (fully opaque) only where the vertex alpha, the solidity, is
                    // over one half. Masked materials are drawn with the opaque ones, before
                    // the see-through puffs, so the puffs always blend over it correctly. As
                    // the fog clears, the cut-off line moves smoothly across the sheet.
                    alpha_mode: AlphaMode::Mask(0.5),
                    // Draw both sides of every face, so the curtains' winding doesn't matter.
                    cull_mode: None,
                    ..default()
                }),
                no_clicks: meshes.add(Mesh::new(
                    PrimitiveTopology::TriangleList,
                    // `MAIN_WORLD` only: it's never drawn, so it isn't sent to the GPU.
                    RenderAssetUsages::MAIN_WORLD,
                )),
            }
        })
        .clone();

    // Forget the old floor's clouds.
    for area in clouds.areas.drain(..) {
        commands.entity(area.entity).despawn();
        meshes.remove(&area.mesh);
    }
    for puff in clouds.puffs.drain(..) {
        commands.entity(puff.entity).despawn();
    }

    // Colours: the floor's palette.
    let palette = palette_of(grid.depth, run.as_deref(), &biomes);
    let colors = CloudColors::from_palette(&palette);
    for (handle, opacity) in assets.puff_materials.iter().zip(PUFF_OPACITY) {
        if let Some(mut material) = cloud_materials.get_mut(handle) {
            material.base.base_color = palette.cloud.with_alpha(opacity);
        }
    }
    clouds.colors = Some(colors);

    // The drawn cover starts where the real one is.
    clouds.drawn = fog
        .cover
        .iter()
        .map(|&c| SecondOrder::new(FADE, c))
        .collect();

    // Split the quads into areas, by the area their middle lies in.
    let mut by_key: HashMap<IVec2, Vec<u32>> = HashMap::default();
    for (index, quad) in grid.quads.iter().enumerate() {
        let middle = quad.iter().map(|&p| grid.point(p).pos).sum::<Vec2>() / 4.0;
        by_key
            .entry(area_key(middle))
            .or_default()
            .push(index as u32);
    }
    let mut keys: Vec<IVec2> = by_key.keys().copied().collect();
    keys.sort_by_key(|k| (k.y, k.x)); // a stable order, so the floor looks the same every time

    clouds.point_areas = vec![Vec::new(); grid.len()];
    for key in &keys {
        let quads = by_key.remove(key).unwrap_or_default();
        let area_index = clouds.areas.len() as u32;
        for &q in &quads {
            for p in grid.quads[q as usize] {
                let list = &mut clouds.point_areas[p.index()];
                if !list.contains(&area_index) {
                    list.push(area_index);
                }
            }
        }
        let built = area_mesh(&grid, &quads, &fog.cover, colors);
        let shown = built.is_some();
        // An empty mesh has nothing to draw (and the renderer warns about it): start with a
        // single invisible triangle and keep the entity hidden until there is something.
        let mesh = meshes.add(built.unwrap_or_else(placeholder_mesh));
        let entity = commands
            .spawn((
                Name::new("Cloud sheet"),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(assets.sheet_material.clone()),
                SimplifiedMesh(assets.no_clicks.clone()),
                NotShadowCaster,
                NotShadowReceiver,
                Transform::default(),
                visibility(shown),
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        clouds.areas.push(Area {
            entity,
            mesh,
            quads,
            dirty: false,
        });

        for spot in puff_spots(&grid, *key) {
            let amount = puff_amount(fog.cover[spot.point.index()], spot.threshold);
            let shown = amount > 0.02;
            let step = puff_opacity_step(fog.cover[spot.point.index()]);
            let entity = commands
                .spawn((
                    Name::new("Cloud puff"),
                    Mesh3d(if spot.big {
                        assets.big.clone()
                    } else {
                        assets.small.clone()
                    }),
                    MeshMaterial3d(assets.puff_materials[step].clone()),
                    SimplifiedMesh(assets.no_clicks.clone()),
                    NotShadowCaster,
                    NotShadowReceiver,
                    Transform::from_translation(spot.rest)
                        .with_rotation(Quat::from_rotation_y(spot.yaw))
                        .with_scale(PUFF_SHAPE * spot.size * amount),
                    visibility(shown),
                    DespawnOnExit(AppState::InRun),
                ))
                .id();
            clouds.puffs.push(Puff {
                entity,
                spot,
                shown,
                step,
            });
        }
    }
    clouds.depth = fog.depth;
    debug!(
        "clouds: floor {} built, {} areas, {} puffs, in {:.1} ms",
        grid.depth,
        clouds.areas.len(),
        clouds.puffs.len(),
        started.elapsed().as_secs_f32() * 1000.0
    );
}

/// Moves each point's drawn cover towards the real one and rebuilds the areas that changed.
pub(super) fn fade_clouds(
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    fog: Res<FogCover>,
    mut clouds: ResMut<Clouds>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut visibilities: Query<&mut Visibility>,
) {
    let Some(grid) = grid else {
        return;
    };
    if clouds.depth != Some(grid.depth) || fog.cover.len() != clouds.drawn.len() {
        return;
    }
    let Some(colors) = clouds.colors else {
        return;
    };
    let dt = sanitize_dt(time.delta_secs());
    let clouds = clouds.as_mut();

    // Step the springs that aren't at rest yet.
    for (i, (spring, &target)) in clouds.drawn.iter_mut().zip(&fog.cover).enumerate() {
        let before = spring.value();
        if (before - target).abs() < 1e-3 && spring.velocity().abs() < 1e-2 {
            if before == target {
                continue; // at rest: the usual case
            }
            spring.reset(target); // close enough: settle exactly
        } else {
            spring.update(dt, target);
        }
        for &area in &clouds.point_areas[i] {
            clouds.areas[area as usize].dirty = true;
        }
    }

    // Rebuild the areas that changed.
    if !clouds.areas.iter().any(|a| a.dirty) {
        return;
    }
    let started = Instant::now();
    let drawn: Vec<f32> = clouds
        .drawn
        .iter()
        .map(|s| s.value().clamp(0.0, 1.0))
        .collect();
    let mut rebuilt = 0;
    for area in clouds.areas.iter_mut().filter(|a| a.dirty) {
        area.dirty = false;
        rebuilt += 1;
        let built = area_mesh(&grid, &area.quads, &drawn, colors);
        let shown = built.is_some();
        if let Some(mesh) = built
            && let Some(mut existing) = meshes.get_mut(&area.mesh)
        {
            *existing = mesh;
        }
        if let Ok(mut v) = visibilities.get_mut(area.entity) {
            v.set_if_neq(visibility(shown));
        }
    }
    debug!(
        "clouds: rebuilt {rebuilt} areas in {:.2} ms",
        started.elapsed().as_secs_f32() * 1000.0
    );
}

/// Drifts, bobs and sizes the puffs: each one is as big as its point is covered (`puff_amount`).
pub(super) fn drift_puffs(
    time: Res<Time>,
    clouds: Option<ResMut<Clouds>>,
    mut puffs: Query<(
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<CloudMaterial>,
    )>,
) {
    let Some(mut clouds) = clouds else {
        return;
    };
    let t = time.elapsed_secs();
    let clouds = clouds.as_mut();
    let Some(assets) = &clouds.assets else {
        return;
    };
    if clouds.drawn.is_empty() {
        return;
    }
    for puff in &mut clouds.puffs {
        let Some(spring) = clouds.drawn.get(puff.spot.point.index()) else {
            continue;
        };
        let amount = puff_amount(spring.value(), puff.spot.threshold);
        let shown = amount > 0.02;
        if !shown && !puff.shown {
            continue; // stays hidden: nothing to do
        }
        let Ok((mut transform, mut visibility, mut material)) = puffs.get_mut(puff.entity) else {
            continue;
        };
        puff.shown = shown;
        visibility.set_if_neq(self::visibility(shown));
        // Thinner cover, more see-through: swap to another step's material when it changes.
        let step = puff_opacity_step(spring.value());
        if step != puff.step {
            puff.step = step;
            material.0 = assets.puff_materials[step].clone();
        }
        // Shrinking towards the middle reads as the puff thinning out; it also sinks a little.
        let breathe = 1.0 + 0.04 * (t * 0.4 + puff.spot.phase * TAU).sin();
        transform.translation =
            puff.spot.rest + drift(t, puff.spot.phase) - Vec3::Y * (1.0 - amount) * 1.5;
        transform.scale = PUFF_SHAPE * (puff.spot.size * amount * breathe);
    }
}

/// `OnExit(AppState::InRun)`: the cloud entities are despawned with the run (`DespawnOnExit`).
pub(super) fn forget_clouds(mut clouds: ResMut<Clouds>, mut fog: ResMut<FogCover>) {
    let assets = clouds.assets.take();
    *clouds = Clouds {
        assets, // the shared meshes and materials can be used again next run
        ..default()
    };
    *fog = FogCover::default();
}

fn visibility(shown: bool) -> Visibility {
    // `Inherited` (not `Visible`) = "visible if the parent is": the usual "shown" value.
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// One invisible, zero-area triangle.
fn placeholder_mesh() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 3])
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;
    use crate::map::explore::tests::{id, walled_grid};

    const COLORS: CloudColors = CloudColors {
        cloud: LinearRgba::WHITE,
        sky: LinearRgba::BLACK,
    };

    fn all_quads(grid: &FloorGrid) -> Vec<u32> {
        (0..grid.quads.len() as u32).collect()
    }

    fn alphas(mesh: &Mesh) -> Vec<f32> {
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(colors)) => colors.iter().map(|c| c[3]).collect(),
            _ => Vec::new(),
        }
    }

    /// Vertices below the ground: only curtains reach there.
    fn curtain_vertices(mesh: &Mesh) -> usize {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().filter(|p| p[1] < -0.5).count(),
            _ => 0,
        }
    }

    #[test]
    fn solidity_starts_where_the_mist_ends() {
        assert_eq!(solidity(0.0), 0.0);
        assert_eq!(solidity(MIST[0]), 0.0);
        assert_eq!(solidity(MIST[1]), 0.0);
        assert_eq!(solidity(1.0), 1.0);
    }

    #[test]
    fn nothing_covered_means_no_mesh() {
        let grid = walled_grid();
        let cover = vec![0.0; grid.len()];
        assert!(area_mesh(&grid, &all_quads(&grid), &cover, COLORS).is_none());
    }

    #[test]
    fn a_covered_point_is_opaque_and_closed_by_curtains() {
        let grid = walled_grid();
        let mut cover = vec![0.0; grid.len()];
        cover[id(2, 2).index()] = 1.0;
        let mesh = area_mesh(&grid, &all_quads(&grid), &cover, COLORS).unwrap();
        // Its 4 quarters, all opaque: a top (4 vertices) and 2 short curtains (4 vertices).
        let opaque = alphas(&mesh).iter().filter(|&&a| a == 1.0).count();
        assert_eq!(opaque, 4 * 4 + 4 * 2 * 4);
        // 8 curtains, each reaching below the ground with 2 of its vertices.
        assert_eq!(curtain_vertices(&mesh), 4 * 2 * 2);
    }

    #[test]
    fn mist_has_no_base_only_sparse_puffs() {
        let grid = walled_grid();
        let mut cover = vec![0.0; grid.len()];
        cover[id(2, 2).index()] = MIST[1];
        assert!(area_mesh(&grid, &all_quads(&grid), &cover, COLORS).is_none());
        // Some puffs stand in the mist, all of them over fully covered ground.
        assert!(puff_amount(MIST[0], 0.1) > 0.0);
        assert_eq!(puff_amount(MIST[0], 0.6), 0.0);
        assert_eq!(puff_amount(1.0, 0.85), 1.0);
        assert_eq!(puff_amount(0.0, 0.0), 0.0);
    }

    #[test]
    fn puffs_are_see_through_at_the_edge_and_opaque_inside() {
        assert_eq!(puff_opacity_step(MIST[0]), 0);
        assert!(puff_opacity_step(MIST[1]) > 0);
        assert_eq!(puff_opacity_step(1.0), PUFF_OPACITY.len() - 1);
        assert_eq!(PUFF_OPACITY[PUFF_OPACITY.len() - 1], 1.0);
    }

    #[test]
    fn a_fully_covered_floor_has_no_inner_curtains() {
        let grid = walled_grid();
        let cover = vec![1.0; grid.len()];
        let mesh = area_mesh(&grid, &all_quads(&grid), &cover, COLORS).unwrap();
        assert_eq!(mesh.count_vertices(), grid.quads.len() * 4 * 4, "tops only");
    }

    #[test]
    fn abyss_quarters_are_covered_when_their_quad_is_covered() {
        let mut grid = walled_grid();
        let edge = id(0, 0);
        grid.point_mut(edge).terrain = Terrain::Void;
        let mut cover = vec![1.0; grid.len()];
        cover[edge.index()] = 0.0;
        let covers_edge = |cover: &[f32]| {
            let mesh = area_mesh(&grid, &all_quads(&grid), cover, COLORS).unwrap();
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return false;
            };
            let at = grid.point(edge).pos;
            positions
                .iter()
                .any(|p| Vec2::new(p[0], p[2]).distance(at) < 1e-4)
        };
        assert!(covers_edge(&cover), "everything around it is covered");
        // Once a point of its quad is explored, the abyss quarter stays open (the explored
        // ground's cliffs must stay visible).
        let quad = grid.quads.iter().find(|q| q.contains(&edge)).unwrap();
        for &p in quad {
            cover[p.index()] = 0.0;
        }
        assert!(!covers_edge(&cover));
    }

    #[test]
    fn puffs_sit_on_land_only() {
        let mut grid = walled_grid();
        for x in 0..9 {
            grid.point_mut(id(x, 6)).terrain = Terrain::Void;
        }
        grid.finish();
        let mut keys: Vec<IVec2> = grid.points.iter().map(|p| area_key(p.pos)).collect();
        keys.dedup();
        let spots: Vec<PuffSpot> = keys.iter().flat_map(|&k| puff_spots(&grid, k)).collect();
        assert!(spots.len() > 5, "{} puffs", spots.len());
        assert!(spots.iter().all(|s| grid.terrain(s.point) != Terrain::Void));
        // The same floor gets the same puffs (cosmetic, but stable).
        assert_eq!(puff_spots(&grid, keys[0]), puff_spots(&grid, keys[0]));
    }
}
