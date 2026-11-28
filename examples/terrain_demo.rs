//! Terrain demo: a 96 × 96 lattice floor with hand-set heights and terrain, meshed by the
//! `terrain` module (dual grid + wave function collapse). With `FLOOR=n` it shows the real
//! floors from `world_gen` instead (see "Generated floors" below).
//!
//! `cargo run --example terrain_demo`
//!
//! Keys:
//! - `R`: re-roll the variants (new seed; the layout stays the same)
//! - `B`: next biome (Verdant Ruins, Frost Caverns, Tower Arena), each with its terrain style
//!   (`BiomeDef::terrain_style`: ruins, ice caves, arena) and prop density (`layout.props`)
//! - `T`: try another terrain style on this biome (ruins, ice_caves, arena, and "volcano", an
//!   unknown name, to see the plain fallback), back to the biome's own after the last one
//! - `[` / `]`: less / more props (prop density override)
//! - `H`: ground-height check overlay (green = drawn ground matches `FloorGrid::ground_height`,
//!   red = it doesn't; the summary is shown and logged)
//! - `O`: open the secret wall and the locked door (only the chunks around them are rebuilt)
//! - `G`: show the point grid
//! - arrows: orbit / tilt, mouse wheel: zoom, `W A S D`: move around
//!
//! Environment: `SIZE=48` for another floor size, `SEED=7` for the first seed,
//! `LOOK=-60,20,40` to start looking at world (x, z) from 40 m away (`LOOK=-60,20,40,0.8,0.5`:
//! also the orbit's yaw and pitch, in radians),
//! `SCREENSHOT=out.png` saves a screenshot once the terrain is built and quits
//! (`CHECK=1` turns the height check on first, `BIOME=1` starts with the second biome,
//! `OPEN=1` opens the secret wall and the door before the screenshot, `STYLE=ice_caves` and
//! `PROPS=0.8` override the terrain style and prop density).
//!
//! Generated floors: `FLOOR=1` starts on floor 1 of the tower rolled from `SEED` (`SEED` is then
//! the run's seed). Extra keys: `N` / `P` next / previous floor, `L` height levels on / off for
//! every biome (floors are flat by default; `LEVELS=1` starts with them on), `F` fog of war (a
//! flat grey stand-in for the map's clouds, as if only the ground within 14 m of the player start
//! was explored; `FOG=1` starts with it). `B` gives the shown floor the next biome, `R` is off (the seed shapes the
//! floor). `GEN_BIOME=frost_caverns` starts with that biome on the shown floor.
//!
//! What's on the hand-made floor: rolling ground, a plateau with ramps and a second level, a high block
//! with a two-level cliff, a river with a bridge and a ford that falls into a lower basin and
//! into the abyss at both ends, a pond, a walled ruin with a locked door and a secret wall, a
//! colonnade, and a chasm with a bridge.

use bevy::asset::RenderAssetUsages;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::mouse::MouseWheel;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::{FROST_CAVERNS, TOWER_ARENA, VERDANT_RUINS};
use project_x::core::CorePlugin;
use project_x::core::biomes::BiomeDef;
use project_x::core::grid::{
    FloorGrid, LAYER_HEIGHT, POINT_SPACING, PointId, Spawn, SpawnKind, Terrain,
};
use project_x::core::ids::BiomeId;
use project_x::core::messages::FloorGenerated;
use project_x::core::registry::Registry;
use project_x::core::rng::RunRng;
use project_x::core::states::{AppState, RunState};
use project_x::terrain::{TerrainDebug, TerrainPlugin, api::TerrainChunk};
use project_x::world_gen::WorldGenPlugin;
use project_x::world_gen::api::{DescendRequested, TravelRequested};

/// The demo floor's depth (floor 1).
const DEPTH: u32 = 1;
const BIOMES: [BiomeId; 3] = [VERDANT_RUINS, FROST_CAVERNS, TOWER_ARENA];
/// Styles `T` cycles through (`None` = the biome's own). "volcano" doesn't exist: it shows the
/// fallback to the plain style.
const STYLES: [Option<&str>; 5] = [
    None,
    Some("ruins"),
    Some("ice_caves"),
    Some("arena"),
    Some("volcano"),
];

fn main() {
    let start_floor: Option<u32> = std::env::var("FLOOR").ok().and_then(|f| f.parse().ok());
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Terrain demo".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(FrameTimeDiagnosticsPlugin::default())
    .add_plugins((CorePlugin, BaseContentPlugin, TerrainPlugin))
    // Skip the menus: the terrain is built while in a run.
    .insert_state(AppState::InRun)
    .insert_resource(Demo {
        seed: std::env::var("SEED")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1),
        biome: std::env::var("BIOME")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
            % BIOMES.len(),
        show_grid: false,
        generated: start_floor,
        fog: std::env::var("FOG").is_ok(),
    })
    .insert_resource(initial_orbit(start_floor.is_some()))
    // `PostStartup`: after `CorePlugin` has rolled the run (`RunState`) in `Startup`.
    .add_systems(PostStartup, setup)
    .add_systems(
        Update,
        (
            controls,
            update_camera,
            draw_grid,
            update_help,
            update_fog,
            screenshot_and_quit,
        ),
    );
    // The keys can ask `world_gen` for another floor; its messages must exist in both modes.
    project_x::world_gen::api::register(&mut app);
    if start_floor.is_some() {
        // The real floor generator builds the floors (it sends `FloorGenerated`).
        app.add_plugins(WorldGenPlugin)
            .add_systems(Update, (floor_keys, levels_key));
        if std::env::var("LEVELS").is_ok() {
            toggle_levels(app.world_mut());
        }
    }
    app.run();
}

#[derive(Resource)]
struct Demo {
    seed: u64,
    biome: usize,
    show_grid: bool,
    /// `Some(first floor)`: real floors from `world_gen` instead of the hand-made one.
    generated: Option<u32>,
    /// Cover all but the ground around the player start with the map's fog-of-war shroud.
    fog: bool,
}

impl Demo {
    /// The depth whose terrain is shown.
    fn depth(&self, run: &RunState) -> u32 {
        if self.generated.is_some() {
            run.depth
        } else {
            DEPTH
        }
    }
}

#[derive(Resource)]
struct Orbit {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

#[derive(Component)]
struct HelpText;

/// The starting camera; `LOOK=x,z,distance` (world meters) starts somewhere else.
fn initial_orbit(generated: bool) -> Orbit {
    let look: Vec<f32> = std::env::var("LOOK")
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    match look[..] {
        [x, z, distance] => Orbit {
            target: Vec3::new(x, 0.0, z),
            yaw: 0.8,
            pitch: 0.8,
            distance,
        },
        [x, z, distance, yaw, pitch] => Orbit {
            target: Vec3::new(x, 0.0, z),
            yaw,
            pitch,
            distance,
        },
        _ => Orbit {
            target: Vec3::ZERO,
            yaw: 0.8,
            pitch: 0.95,
            distance: if generated { 110.0 } else { 150.0 },
        },
    }
}

fn setup(
    mut commands: Commands,
    mut demo: ResMut<Demo>,
    mut run: ResMut<RunState>,
    mut debug: ResMut<TerrainDebug>,
    mut floors: MessageWriter<FloorGenerated>,
    mut travel: MessageWriter<TravelRequested>,
) {
    debug.height_check = std::env::var("CHECK").is_ok();
    debug.style_override = std::env::var("STYLE").ok();
    debug.prop_density_override = std::env::var("PROPS").ok().and_then(|s| s.parse().ok());
    demo.show_grid = std::env::var("GRID").is_ok();
    if let Some(depth) = demo.generated {
        // `CorePlugin` rolled the tower from `SEED`; go to the wanted floor.
        if let Ok(name) = std::env::var("GEN_BIOME") {
            // `BiomeId` wants a `&'static str`; leaking one small string in a demo is fine.
            set_biome(&mut run, depth, BiomeId(Box::leak(name.into_boxed_str())));
        }
        travel.write(TravelRequested { depth });
    } else {
        let size = std::env::var("SIZE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(96u32)
            .max(16);
        commands.insert_resource(demo_floor(size));
        // The terrain reads the floor's biome from the run's tower plan.
        set_biome(&mut run, DEPTH, BIOMES[demo.biome]);
        commands.insert_resource(RunRng::new(demo.seed));
        floors.write(FloorGenerated { depth: DEPTH });
    }

    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(40.0, 60.0, 15.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((Camera3d::default(), Transform::default()));
    commands.spawn((
        HelpText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
}

fn set_biome(run: &mut RunState, depth: u32, biome: BiomeId) {
    if let Some(floor) = run.plan.floors.get_mut(depth as usize) {
        floor.biome = Some(biome);
    }
}

// ---------------------------------------------------------------------------------------------
// The floor (hand-set heights and terrain on a distorted lattice)
// ---------------------------------------------------------------------------------------------

/// Builds the demo floor. Regions are written for a 96 × 96 lattice and scaled to `size`.
fn demo_floor(size: u32) -> FloorGrid {
    let mut grid = FloorGrid::lattice(DEPTH, size, size);
    let scale = 96.0 / size as f32;

    for z in 0..size {
        for x in 0..size {
            let id = FloorGrid::lattice_id(size, x, z);
            // Coordinates in the 96 × 96 design space.
            let (fx, fz) = (x as f32 * scale, z as f32 * scale);
            let (terrain, height) = paint(fx, fz);
            let point = grid.point_mut(id);
            point.terrain = terrain;
            point.height = height;

            // Distort the lattice with smooth waves, so no quad is square. The border stays put.
            if x > 0 && z > 0 && x + 1 < size && z + 1 < size {
                let (a, b) = (x as f32, z as f32);
                let warp = Vec2::new(
                    (a * 0.37 + b * 0.21).sin() + 0.6 * (b * 0.53 - a * 0.17).sin(),
                    (b * 0.33 - a * 0.27).sin() + 0.6 * (a * 0.49 + b * 0.11).cos(),
                );
                point.pos += warp * 0.22 * POINT_SPACING;
            }
        }
    }
    let start = grid.nearest_point(Vec3::ZERO).unwrap();
    grid.spawns.push(Spawn {
        point: start,
        kind: SpawnKind::PlayerStart,
    });
    grid.finish();
    grid
}

/// Terrain and height at a point of the 96 × 96 design.
fn paint(x: f32, z: f32) -> (Terrain, u8) {
    use Terrain::*;
    let inside = |x0: f32, x1: f32, z0: f32, z1: f32| x >= x0 && x <= x1 && z >= z0 && z <= z1;
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;

    // The island: a wobbly circle.
    let (dx, dz) = (x - 47.5, z - 47.5);
    let angle = dz.atan2(dx);
    let radius = 43.0 + 2.5 * (angle * 5.0).sin() + 1.5 * (angle * 3.0 + 1.0).cos();
    if (dx * dx + dz * dz).sqrt() > radius {
        return (Void, 0);
    }

    // A river at height 1 crossing the island (it falls into the abyss at both ends), with a
    // bridge and a ford.
    let river = 50.0 + 2.0 * (x / 8.0).sin();
    if (z - river).abs() <= 1.2 {
        if near(x, 30.0) {
            return (Bridge, 1);
        }
        if (60.0..=62.0).contains(&x) {
            return (ShallowLiquid, 1);
        }
        return (Liquid, 1);
    }
    // A basin one level lower, south of the river: the river spills into it (waterfall).
    if inside(10.0, 24.0, river + 1.3, 64.0) {
        return (Ground, 0);
    }

    // A plateau with a second level and a pond, reached by ramps.
    if inside(16.0, 40.0, 14.0, 38.0) {
        if inside(20.0, 30.0, 18.0, 28.0) {
            if near(x, 30.0) && (22.0..=23.0).contains(&z) {
                return (Ramp, 3);
            }
            return (Ground, 3);
        }
        if inside(33.0, 37.0, 31.0, 35.0) {
            return (Liquid, 2);
        }
        if near(x, 40.0) && (25.0..=27.0).contains(&z) {
            return (Ramp, 2);
        }
        return (Ground, 2);
    }

    // A hill with a ramp, and a high block on it with a two-level cliff.
    if inside(56.0, 80.0, 12.0, 34.0) {
        if inside(70.0, 80.0, 12.0, 20.0) {
            return (Ground, 4);
        }
        if near(z, 34.0) && (66.0..=68.0).contains(&x) {
            return (Ramp, 2);
        }
        return (Ground, 2);
    }

    // A walled ruin with a locked door and a secret wall.
    if inside(20.0, 40.0, 70.0, 85.0) {
        let on_wall = near(x, 20.0) || near(x, 40.0) || near(z, 70.0) || near(z, 85.0);
        if on_wall {
            if near(x, 30.0) && near(z, 70.0) {
                return (LockedDoor, 1);
            }
            if near(x, 40.0) && near(z, 78.0) {
                return (SecretWall, 1);
            }
            return (Wall, 1);
        }
        return (Ground, 1);
    }

    // A colonnade.
    if near(z, 62.0) && (48.0..=80.0).contains(&x) && (x as i32) % 4 == 0 {
        return (Wall, 1);
    }

    // A chasm with a bridge.
    if inside(62.0, 64.0, 66.0, 92.0) {
        if near(z, 78.0) {
            return (Bridge, 1);
        }
        return (Void, 0);
    }

    // Stairs down somewhere (drawn as ground; the stairs entity is world_gen's job).
    if near(x, 75.0) && near(z, 75.0) {
        return (StairsDown, 1);
    }
    (Ground, 1)
}

// ---------------------------------------------------------------------------------------------
// Controls, camera, overlay
// ---------------------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut wheel: MessageReader<MouseWheel>,
    mut demo: ResMut<Demo>,
    mut orbit: ResMut<Orbit>,
    mut run: ResMut<RunState>,
    mut debug: ResMut<TerrainDebug>,
    grid: Option<ResMut<FloorGrid>>,
    biomes: Res<Registry<BiomeDef>>,
    mut commands: Commands,
    mut floors: MessageWriter<FloorGenerated>,
    mut travel: MessageWriter<TravelRequested>,
) {
    let depth = demo.depth(&run);
    if keys.just_pressed(KeyCode::KeyR) && demo.generated.is_none() {
        demo.seed += 1;
        commands.insert_resource(RunRng::new(demo.seed));
        floors.write(FloorGenerated { depth });
    }
    if keys.just_pressed(KeyCode::KeyB) {
        demo.biome = (demo.biome + 1) % BIOMES.len();
        // Show the new biome as it is: its own style and prop density.
        debug.style_override = None;
        debug.prop_density_override = None;
        set_biome(&mut run, depth, BIOMES[demo.biome]);
        if demo.generated.is_some() {
            // Same seed, other layout rules: generate the floor again.
            travel.write(TravelRequested { depth });
        } else {
            floors.write(FloorGenerated { depth });
        }
    }
    if keys.just_pressed(KeyCode::KeyF) {
        demo.fog = !demo.fog;
    }
    if keys.just_pressed(KeyCode::KeyH) {
        debug.height_check = !debug.height_check;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        let current = STYLES
            .iter()
            .position(|&s| s == debug.style_override.as_deref());
        let next = current.map_or(0, |i| (i + 1) % STYLES.len());
        debug.style_override = STYLES[next].map(String::from);
        floors.write(FloorGenerated { depth });
    }
    let more = keys.just_pressed(KeyCode::BracketRight) as i32 as f32
        - keys.just_pressed(KeyCode::BracketLeft) as i32 as f32;
    if more != 0.0 {
        let biome_density = biomes
            .get(BIOMES[demo.biome])
            .map_or(0.3, |b| b.layout.props);
        let density = debug.prop_density_override.unwrap_or(biome_density);
        debug.prop_density_override = Some((density + 0.1 * more).clamp(0.0, 1.0));
        floors.write(FloorGenerated { depth });
    }
    if keys.just_pressed(KeyCode::KeyG) {
        demo.show_grid = !demo.show_grid;
    }
    if keys.just_pressed(KeyCode::KeyO)
        && let Some(mut grid) = grid
    {
        open_secrets(&mut grid);
    }

    let dt = time.delta_secs();
    let axis = |plus: KeyCode, minus: KeyCode| {
        keys.pressed(plus) as i32 as f32 - keys.pressed(minus) as i32 as f32
    };
    orbit.yaw += axis(KeyCode::ArrowRight, KeyCode::ArrowLeft) * dt;
    orbit.pitch = (orbit.pitch + axis(KeyCode::ArrowUp, KeyCode::ArrowDown) * dt).clamp(0.3, 1.45);
    let forward = -Vec3::new(orbit.yaw.cos(), 0.0, orbit.yaw.sin());
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    let pan =
        forward * axis(KeyCode::KeyW, KeyCode::KeyS) + right * axis(KeyCode::KeyD, KeyCode::KeyA);
    let speed = orbit.distance * 0.8;
    orbit.target += pan * speed * dt;
    for event in wheel.read() {
        orbit.distance = (orbit.distance - event.y * 4.0).clamp(10.0, 200.0);
    }
}

/// Generated floors: `N` next floor (like taking the stairs), `P` previous floor.
fn floor_keys(
    keys: Res<ButtonInput<KeyCode>>,
    run: Res<RunState>,
    mut descend: MessageWriter<DescendRequested>,
    mut travel: MessageWriter<TravelRequested>,
) {
    if keys.just_pressed(KeyCode::KeyN) {
        descend.write(DescendRequested);
    }
    if keys.just_pressed(KeyCode::KeyP) {
        travel.write(TravelRequested {
            depth: run.depth.saturating_sub(1),
        });
    }
}

/// Height levels `L` switches on (every biome is flat by default).
const DEMO_HEIGHT_LEVELS: (u8, u8) = (1, 2);

/// `L`: height levels on or off for every biome, then generate the shown floor again.
/// An exclusive system (`&mut World`), because it swaps a whole registry.
fn levels_key(world: &mut World) {
    if !world
        .resource::<ButtonInput<KeyCode>>()
        .just_pressed(KeyCode::KeyL)
    {
        return;
    }
    toggle_levels(world);
    let depth = world.resource::<RunState>().depth;
    world.write_message(TravelRequested { depth });
}

/// Switches every biome between flat and `DEMO_HEIGHT_LEVELS`. Registries can't change a
/// definition in place, so this builds a new biome registry and swaps it in.
fn toggle_levels(world: &mut World) {
    let old = world.resource::<Registry<BiomeDef>>();
    let on = old.iter().all(|b| b.layout.height_levels == (0, 0));
    let mut new = Registry::<BiomeDef>::default();
    for biome in old.iter() {
        let mut biome = biome.clone();
        biome.layout.height_levels = if on { DEMO_HEIGHT_LEVELS } else { (0, 0) };
        new.register(biome);
    }
    world.insert_resource(new);
}

/// The map's fog-of-war shroud (`F`): everything farther than `FOG_RADIUS` from the player start
/// counts as unexplored and is covered, like in the game.
#[derive(Component)]
struct DemoShroud;

const FOG_RADIUS: f32 = 14.0;

fn update_fog(
    demo: Res<Demo>,
    grid: Option<Res<FloorGrid>>,
    old: Query<Entity, With<DemoShroud>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(grid) = grid else {
        return;
    };
    if !demo.is_changed() && !grid.is_changed() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    if !demo.fog {
        return;
    }
    let start = grid
        .spawns
        .iter()
        .find(|s| s.kind == SpawnKind::PlayerStart)
        .map_or(Vec2::ZERO, |s| grid.point(s.point).pos);
    // A flat grey sheet over every quad with no point near the start. The game draws drifting
    // cloud puffs instead (`map_demo`), which need the whole map module.
    let fogged = |p: PointId| {
        grid.terrain(p) != Terrain::Void && grid.point(p).pos.distance(start) > FOG_RADIUS
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    for quad in grid.quads.iter().filter(|q| q.iter().all(|&p| fogged(p))) {
        let top = quad
            .iter()
            .map(|&p| grid.point(p).height as f32 * LAYER_HEIGHT)
            .fold(f32::MIN, f32::max)
            + 1.5;
        let corner = |i: usize| {
            let pos = grid.point(quad[i]).pos;
            [pos.x, top, pos.y]
        };
        positions.extend([
            corner(0),
            corner(1),
            corner(2),
            corner(0),
            corner(2),
            corner(3),
        ]);
    }
    if positions.is_empty() {
        return;
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    commands.spawn((
        DemoShroud,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.75, 0.76, 0.8),
            unlit: true,
            cull_mode: None,
            ..default()
        })),
    ));
}

/// What the chests/map modules will do when a door is unlocked or a secret found: the point
/// simply becomes ground. The terrain notices and rebuilds the chunks around it.
fn open_secrets(grid: &mut FloorGrid) {
    let closed: Vec<_> = grid
        .ids()
        .filter(|&id| matches!(grid.terrain(id), Terrain::SecretWall | Terrain::LockedDoor))
        .collect();
    for id in closed {
        grid.point_mut(id).terrain = Terrain::Ground;
    }
}

fn update_camera(orbit: Res<Orbit>, mut camera: Query<&mut Transform, With<Camera3d>>) {
    let offset = Vec3::new(
        orbit.yaw.cos() * orbit.pitch.cos(),
        orbit.pitch.sin(),
        orbit.yaw.sin() * orbit.pitch.cos(),
    ) * orbit.distance;
    for mut transform in &mut camera {
        *transform =
            Transform::from_translation(orbit.target + offset).looking_at(orbit.target, Vec3::Y);
    }
}

/// The point grid: lines between neighbours at their heights, coloured by terrain.
fn draw_grid(demo: Res<Demo>, grid: Option<Res<FloorGrid>>, mut gizmos: Gizmos) {
    let Some(grid) = grid.filter(|_| demo.show_grid) else {
        return;
    };
    for id in grid.ids() {
        let color = match grid.terrain(id) {
            Terrain::Void => continue,
            Terrain::Ramp => Color::srgb(1.0, 0.8, 0.2),
            Terrain::Liquid | Terrain::ShallowLiquid => Color::srgb(0.3, 0.6, 1.0),
            Terrain::Bridge => Color::srgb(0.8, 0.5, 0.2),
            Terrain::Wall | Terrain::SecretWall | Terrain::LockedDoor => Color::srgb(1.0, 0.3, 0.3),
            _ => Color::srgba(1.0, 1.0, 1.0, 0.5),
        };
        let from = grid.world_pos(id) + Vec3::Y * 0.05;
        for &n in &grid.neighbors[id.index()] {
            if n > id && grid.terrain(n) != Terrain::Void {
                gizmos.line(from, grid.world_pos(n) + Vec3::Y * 0.05, color);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
fn update_help(
    demo: Res<Demo>,
    run: Res<RunState>,
    debug: Res<TerrainDebug>,
    biomes: Res<Registry<BiomeDef>>,
    diagnostics: Res<DiagnosticsStore>,
    chunks: Query<(), With<TerrainChunk>>,
    mut text: Query<&mut Text, With<HelpText>>,
) {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let shown = run
        .plan
        .floor(demo.depth(&run))
        .and_then(|f| f.biome)
        .unwrap_or(BIOMES[demo.biome]);
    let def = biomes.get(shown);
    let biome = def.map_or("?", |b| b.name);
    let style = match &debug.style_override {
        Some(style) => format!("{style} (T)"),
        None => def.map_or("?", |b| b.terrain_style).to_string(),
    };
    let density = debug
        .prop_density_override
        .or(def.map(|b| b.layout.props))
        .unwrap_or(0.0);
    let check = match (debug.height_check, debug.summary) {
        (false, _) => "off (H)".to_string(),
        (true, None) => "checking...".to_string(),
        (true, Some(s)) => format!(
            "{} samples, {} off, largest error {:.3} m",
            s.samples, s.failures, s.max_error
        ),
    };
    let generated = match demo.generated {
        Some(_) => format!(
            "\nfloor {} (levels {})   N / P: next / previous floor   L: height levels   \
             F: fog of war",
            run.depth,
            if def.is_some_and(|b| b.layout.height_levels != (0, 0)) {
                "on"
            } else {
                "off"
            }
        ),
        None => String::new(),
    };
    for mut text in &mut text {
        text.0 = format!(
            "{biome}, style {style}, props {density:.1}, seed {}   {} chunks   {fps:.0} fps\n\
             height check: {check}\n\
             R: re-roll variants   B: biome   T: style   [ ]: props   H: height check\n\
             O: open secrets   G: grid   arrows: orbit   wheel: zoom   WASD: move{generated}",
            demo.seed,
            chunks.iter().count(),
        );
    }
}

/// `SCREENSHOT=path`: once the terrain exists, wait a moment, save a screenshot and quit.
/// With `OPEN=1`, the secret wall and the door are opened first.
fn screenshot_and_quit(
    mut commands: Commands,
    chunks: Query<(), With<TerrainChunk>>,
    grid: Option<ResMut<FloorGrid>>,
    mut frames: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    if chunks.is_empty() {
        return;
    }
    *frames += 1;
    match *frames {
        10 if std::env::var("OPEN").is_ok() => {
            if let Some(mut grid) = grid {
                open_secrets(&mut grid);
            }
        }
        60 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        120 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
