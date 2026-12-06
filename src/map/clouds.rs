//! The fog of war's look: a bank of soft, drifting low-poly clouds over unexplored land.
//!
//! `fog` decides how much each point is covered (`FogCover`: 0 clear, 1 fully covered, mist in
//! between). This file draws it as **puffs**: big KayKit cloud models, scattered over the floor
//! (one per `PUFF_SPACING` cell). Their *density* and *opacity* follow the cover, their *size*
//! how far they are from explored ground:
//!
//! - At the fog's edge (the mist) few stand, see-through, so the terrain shows between and
//!   through them. Further in they all stand, opaque.
//! - Next to explored ground they keep their own size, so they don't hang over it. Farther in
//!   (`GROW_FROM` to `GROW_TO` steps) they grow (`DEEP_GROWTH`) until they overlap into one
//!   bank; `deep_clouds_overlap` checks on real floors that no gap opens there, wherever they
//!   drift.
//!
//! Each puff also fades out towards its outline (`CloudMaterial`, `cloud.wesl`), so no cloud
//! ends in a hard edge. They drift and bob a little. All puffs share two meshes and a few
//! materials (one per `PUFF_OPACITY` step), which Bevy draws as instances.
//!
//! What must stay hidden is hidden by `fog` itself, not by the clouds: enemies, chests and
//! remains in unexplored ground are not drawn, and terrain chunks with no explored point in
//! them are not drawn either. The clouds only have to cover the rest of the ground.
//!
//! **Animation:** the cover each point is *drawn* with follows `FogCover` through a
//! `SecondOrder` spring (`FADE`, about half a second). When ground gets explored, its puffs
//! shrink and thin away one by one, instead of popping. Only puffs whose point is still moving
//! change, so a quiet floor costs little and even the Cartographer's Scroll (every point at
//! once) only animates for about half a second.
//!
//! **Clicks** pass through: every puff carries an empty `SimplifiedMesh`, which the player's
//! click ray-cast uses instead of the real mesh.
//!
//! The puffs' placement and motion are cosmetic: they come from a small hash of their position
//! (`hash01`), never from `RunRng`, so the clouds can't change a tower.

use std::f32::consts::TAU;
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::asset::embedded_asset;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::picking::mesh_picking::ray_cast::SimplifiedMesh;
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

/// Height of the puffs' layer above the ground, in meters: over wall props, pillars and most
/// trees.
pub const CLOUD_TOP: f32 = 2.8;
/// Side of the square areas puffs are placed by, in meters (a whole number of puff cells).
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
/// few steps cost far less than one material per puff). The deepest one is opaque, apart from
/// its soft outline.
pub const PUFF_OPACITY: [f32; 5] = [0.25, 0.45, 0.65, 0.85, 1.0];

/// Which `PUFF_OPACITY` step a puff over a point with this cover uses: see-through at the
/// fog's edge, so the ground shows through the clouds, opaque deeper in.
pub fn puff_opacity_step(cover: f32) -> usize {
    let first = MIST[0];
    let t = ((cover - first) / (1.0 - first)).clamp(0.0, 1.0);
    let (thinnest, deepest) = (PUFF_OPACITY[0], PUFF_OPACITY[PUFF_OPACITY.len() - 1]);
    let opacity = thinnest + (deepest - thinnest) * t;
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

/// How far a puff may sit from the middle of its cell, as a fraction of `PUFF_SPACING`.
pub const PUFF_JITTER: f32 = 0.25;
/// How much bigger puffs grow deep in the fog, so neighbours overlap into one bank
/// (`deep_clouds_overlap` checks that it's enough on real floors).
pub const DEEP_GROWTH: f32 = 1.7;
/// The smallest horizontal half-width of the KayKit cloud meshes at scale 1, in meters.
pub const BIG_RADIUS: f32 = 1.09;
pub const SMALL_RADIUS: f32 = 0.83;
/// How far a puff drifts from its rest position, at most (see `drift`).
pub const MAX_DRIFT: f32 = 0.43; // 0.3 sideways in x and z at once

/// Puffs keep their own size up to this many steps from explored ground (`FogCover::steps`)...
pub const GROW_FROM: u32 = 3;
/// ...and reach `DEEP_GROWTH` this many steps in. So the clouds next to where you have been stay
/// small and don't hang over explored ground; only the bank farther in swells into one.
pub const GROW_TO: u32 = 6;

/// How much bigger a puff is drawn over a point this many steps from explored ground.
pub fn deep_growth(steps: u32) -> f32 {
    let t = (steps.saturating_sub(GROW_FROM) as f32 / (GROW_TO - GROW_FROM) as f32).min(1.0);
    1.0 + (DEEP_GROWTH - 1.0) * t * t * (3.0 - 2.0 * t) // smoothstep: eases in and out
}

/// The puffs are squashed a little, so they read as one low bank rather than balls.
const PUFF_SHAPE: Vec3 = Vec3::new(1.0, 0.7, 1.0);
/// How the drawn cover follows the real one: smooth, no overshoot, settled in about 0.5 s.
pub const FADE: MotionParams = MotionParams::new(1.6, 1.0, 0.0);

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
/// nearest to it (cells over the abyss get none), in a layer `CLOUD_TOP` above the ground.
pub fn puff_spots(grid: &FloorGrid, area: IVec2) -> Vec<PuffSpot> {
    let cells = (AREA_SIZE / PUFF_SPACING).round() as i32;
    let origin = area.as_vec2() * AREA_SIZE;
    let mut spots = Vec::new();
    for cz in 0..cells {
        for cx in 0..cells {
            // The cell's number over the whole floor, so neighbouring areas don't repeat.
            let (gx, gz) = (area.x * cells + cx, area.y * cells + cz);
            let random = |salt: u32| hash01(gx, gz, salt.wrapping_add(grid.depth * 7919));
            let jitter = Vec2::new(random(1) - 0.5, random(2) - 0.5) * (2.0 * PUFF_JITTER);
            let at = origin + (Vec2::new(cx as f32, cz as f32) + 0.5 + jitter) * PUFF_SPACING;
            // The nearest land point: the nearest point, or (at the island's edge, where that
            // is abyss) the nearest of its land neighbours. None within a point's spacing:
            // the cell is over the abyss.
            let Some(nearest) = grid.nearest_point(Vec3::new(at.x, 0.0, at.y)) else {
                continue;
            };
            let Some(point) = std::iter::once(nearest)
                .chain(grid.neighbors[nearest.index()].iter().copied())
                .filter(|&q| grid.terrain(q) != Terrain::Void)
                .filter(|&q| grid.point(q).pos.distance(at) <= POINT_SPACING)
                .min_by(|&a, &b| {
                    let da = grid.point(a).pos.distance(at);
                    da.total_cmp(&grid.point(b).pos.distance(at))
                })
            else {
                continue;
            };
            let p = grid.point(point);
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
    /// An empty mesh: never hit by the click ray-cast (see the module docs).
    no_clicks: Handle<Mesh>,
}

/// The clouds of the current floor.
#[derive(Resource, Debug, Default)]
pub(super) struct Clouds {
    /// The floor they were built for.
    depth: Option<u32>,
    assets: Option<CloudAssets>,
    /// The cover each point is drawn with, following `FogCover::cover`.
    drawn: Vec<SecondOrder<f32>>,
    /// The growth each point's puffs are drawn with, following `deep_growth(FogCover::steps)`.
    grown: Vec<SecondOrder<f32>>,
    puffs: Vec<Puff>,
}

/// The palette of the floor at `depth` (the hub has no biome: `HUB_PALETTE`).
fn palette_of(depth: u32, run: Option<&RunState>, biomes: &Registry<BiomeDef>) -> Palette {
    run.and_then(|run| run.plan.floor(depth)?.biome)
        .and_then(|id| biomes.get(id))
        .map_or(HUB_PALETTE, |biome| biome.palette)
}

/// Builds the clouds of a new floor (or the first one) when `FogCover` moves to it: despawns
/// the old floor's and places the puffs. They start at the floor's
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
                no_clicks: meshes.add(Mesh::new(
                    PrimitiveTopology::TriangleList,
                    // `MAIN_WORLD` only: it's never drawn, so it isn't sent to the GPU.
                    RenderAssetUsages::MAIN_WORLD,
                )),
            }
        })
        .clone();

    // Forget the old floor's clouds.
    for puff in clouds.puffs.drain(..) {
        commands.entity(puff.entity).despawn();
    }

    // Colours: the floor's palette.
    let palette = palette_of(grid.depth, run.as_deref(), &biomes);
    for (handle, opacity) in assets.puff_materials.iter().zip(PUFF_OPACITY) {
        if let Some(mut material) = cloud_materials.get_mut(handle) {
            material.base.base_color = palette.cloud.with_alpha(opacity);
        }
    }

    // The drawn cover starts where the real one is.
    clouds.drawn = fog
        .cover
        .iter()
        .map(|&c| SecondOrder::new(FADE, c))
        .collect();
    clouds.grown = fog
        .steps
        .iter()
        .map(|&s| SecondOrder::new(FADE, deep_growth(s)))
        .collect();

    // Place the puffs area by area (every area with a point in it).
    let mut keys: Vec<IVec2> = grid.points.iter().map(|p| area_key(p.pos)).collect();
    keys.sort_by_key(|k| (k.y, k.x)); // a stable order, so the floor looks the same every time
    keys.dedup();
    for key in &keys {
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
                        .with_scale(
                            PUFF_SHAPE
                                * spot.size
                                * amount
                                * clouds.grown[spot.point.index()].value(),
                        ),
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
        "clouds: floor {} built, {} puffs, in {:.1} ms",
        grid.depth,
        clouds.puffs.len(),
        started.elapsed().as_secs_f32() * 1000.0
    );
}

/// Moves each point's drawn cover and growth towards the real ones (`drift_puffs` then sizes
/// the puffs).
pub(super) fn fade_clouds(
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    fog: Res<FogCover>,
    mut clouds: ResMut<Clouds>,
) {
    let Some(grid) = grid else {
        return;
    };
    if clouds.depth != Some(grid.depth)
        || fog.cover.len() != clouds.drawn.len()
        || fog.steps.len() != clouds.grown.len()
    {
        return;
    }
    let dt = sanitize_dt(time.delta_secs());
    let clouds = clouds.as_mut();
    for (spring, &target) in clouds.drawn.iter_mut().zip(&fog.cover) {
        follow(spring, target, dt);
    }
    for (spring, &steps) in clouds.grown.iter_mut().zip(&fog.steps) {
        follow(spring, deep_growth(steps), dt);
    }
}

/// Steps a spring towards `target`, unless it's already there (the usual case: cheap).
fn follow(spring: &mut SecondOrder<f32>, target: f32, dt: f32) {
    let before = spring.value();
    if (before - target).abs() < 1e-3 && spring.velocity().abs() < 1e-2 {
        if before != target {
            spring.reset(target); // close enough: settle exactly
        }
    } else {
        spring.update(dt, target);
    }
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
        let (Some(spring), Some(grown)) = (
            clouds.drawn.get(puff.spot.point.index()),
            clouds.grown.get(puff.spot.point.index()),
        ) else {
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
        transform.scale = PUFF_SHAPE * (puff.spot.size * amount * breathe * grown.value());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::explore::tests::{id, walled_grid};

    #[test]
    fn puffs_grow_only_away_from_explored_ground() {
        assert_eq!(deep_growth(0), 1.0);
        assert_eq!(deep_growth(GROW_FROM), 1.0);
        assert!(deep_growth(GROW_FROM + 1) > 1.0);
        assert_eq!(deep_growth(GROW_TO), DEEP_GROWTH);
        assert_eq!(deep_growth(u32::MAX), DEEP_GROWTH);
    }

    #[test]
    fn the_mist_has_only_sparse_puffs() {
        // Some puffs stand in the mist, all of them over fully covered ground.
        assert!(puff_amount(MIST[0], 0.1) > 0.0);
        assert_eq!(puff_amount(MIST[0], 0.6), 0.0);
        assert_eq!(puff_amount(1.0, 0.85), 1.0);
        assert_eq!(puff_amount(0.0, 0.0), 0.0);
    }

    #[test]
    fn puffs_are_see_through_at_the_edge_and_thicker_inside() {
        assert_eq!(puff_opacity_step(MIST[0]), 0);
        assert!(puff_opacity_step(MIST[1]) > 0);
        assert_eq!(puff_opacity_step(1.0), PUFF_OPACITY.len() - 1);
        assert!(PUFF_OPACITY.windows(2).all(|w| w[0] < w[1]));
    }

    /// Over fully covered ground, the deep clouds overlap enough that every spot (points and
    /// quad middles) is hidden, wherever the puffs drift: seen from above, the puffs over it
    /// let through at most `1 - DEEP_COVER` of the ground. Checked on real generated floors.
    #[test]
    fn deep_clouds_overlap() {
        use crate::content::BaseContentPlugin;
        use crate::core::CorePlugin;
        use crate::core::rng::RunRng;
        use crate::core::tower::FloorKind;

        /// How much of the ground the deep clouds must hide, at least.
        const DEEP_COVER: f32 = 0.85;
        let deepest = PUFF_OPACITY[PUFF_OPACITY.len() - 1];

        let mut app = App::new();
        app.add_plugins((
            bevy::state::app::StatesPlugin,
            CorePlugin,
            BaseContentPlugin,
        ));
        app.update(); // core rolls a run plan at Startup
        let mut plan = app.world().resource::<RunState>().plan.clone();
        let mut worst: f32 = 1.0;
        for (seed, depth) in [(7, 1), (7, 4), (7, 9), (123, 2), (99, 6)] {
            let floor = &mut plan.floors[depth as usize];
            floor.kind = FloorKind::Normal;
            floor.boss = None;
            floor.mini_boss = None;
            let grid = crate::world_gen::api::generate_floor(
                app.world(),
                &RunRng::new(seed),
                &plan,
                depth,
            );
            let mut keys: Vec<IVec2> = grid.points.iter().map(|p| area_key(p.pos)).collect();
            keys.sort_by_key(|k| (k.x, k.y));
            keys.dedup();
            let spots: Vec<PuffSpot> = keys.iter().flat_map(|&k| puff_spots(&grid, k)).collect();
            // How much of the ground at `at` the deep puffs hide, from 0 to 1.
            let hidden = |at: Vec2| {
                let through: f32 = spots
                    .iter()
                    .map(|s| {
                        let radius = if s.big { BIG_RADIUS } else { SMALL_RADIUS };
                        // 0.96: the smallest "breathing" scale.
                        let r = radius * s.size * DEEP_GROWTH * 0.96;
                        // As far as the puff can drift away from this spot.
                        let d = Vec2::new(s.rest.x, s.rest.z).distance(at) + MAX_DRIFT;
                        if d >= r {
                            return 1.0;
                        }
                        // Like a ball seen from above: it faces the camera fully in the middle
                        // and side-on at its outline, and `cloud.wesl` fades it out by that.
                        let facing = (1.0 - (d / r).powi(2)).sqrt();
                        let t = (facing / EDGE_SOFTNESS).clamp(0.0, 1.0);
                        1.0 - deepest * t * t * (3.0 - 2.0 * t)
                    })
                    .product();
                1.0 - through
            };
            // The abyss and the deep liquid between islands (the separator) are skipped: a
            // glimpse of open water through the clouds gives nothing away (see
            // `docs/design/exploration.md`), only the land and what stands on it must stay hidden.
            let skipped = |p: PointId| matches!(grid.terrain(p), Terrain::Void | Terrain::Liquid);
            for quad in &grid.quads {
                if quad.iter().any(|&p| skipped(p)) {
                    continue; // the island's edge: checked through its land points below
                }
                let middle = quad.iter().map(|&p| grid.point(p).pos).sum::<Vec2>() / 4.0;
                worst = worst.min(hidden(middle));
            }
            for id in grid.ids().filter(|&p| !skipped(p)) {
                worst = worst.min(hidden(grid.point(id).pos));
            }
        }
        assert!(
            worst >= DEEP_COVER,
            "a gap: somewhere the deep clouds hide only {:.0}% of the ground",
            worst * 100.0
        );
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
