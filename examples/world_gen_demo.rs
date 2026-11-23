//! Floor layout demo: walks through a tower's floors, drawn with gizmos (no meshes).
//!
//! `cargo run --example world_gen_demo`
//!
//! Keys: `N` next floor (sends `DescendRequested`, like the stairs), `P` previous floor
//! (`TravelRequested`), `B` cycle the shown floor's biome (same seed, so you see what each
//! biome's layout style and rules do with it), `R` new run (new seed), `Left`/`Right` orbit,
//! `Up`/`Down` tilt, mouse wheel zoom.
//!
//! What you see:
//! - one dot per floor point, coloured by terrain (legend on screen), at its height;
//! - grid lines between neighbours on the same level, coloured by height (blue low → orange
//!   high); a level change without a ramp (a cliff) has no line;
//! - spawns as crosses and spheres: player start (white), stairs (magenta), monsters (red,
//!   mini-boss and boss big), chests (yellow, gold-locked: orange), Iron Keys (cyan),
//!   stations (purple), NPCs (green), plants (lime).
//!
//! The demo adds two demo-only biomes ("Demo Peaks": cliffs between zones, up to five levels;
//! "Demo Rift": caverns cut by chasms), so all four barrier kinds show up. Set `DEMO_BIOMES=0` to see only the base game's biomes.
//!
//! `SEED=42` replays a tower; `FLOOR=10` starts on that floor; `BIOME=frost_caverns` (with
//! `FLOOR=`) gives that floor another biome; `SCREENSHOT=out.png` saves a screenshot and quits.
//!
//! (On startup, `core`'s content check logs that no monsters live in the two demo biomes.
//! That's expected: they only exist to show the layouts.)

use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::content::BaseContentPlugin;
use project_x::core::CorePlugin;
use project_x::core::biomes::{Barrier, BiomeDef, Habitat, LayoutRules};
use project_x::core::grid::{FloorGrid, SpawnKind, StationQuality, Terrain};
use project_x::core::ids::{BiomeId, MonsterId};
use project_x::core::items::KeyKind;
use project_x::core::monsters::{MonsterDef, MonsterRank};
use project_x::core::registry::{RegisterContent, Registry};
use project_x::core::rng::RunRng;
use project_x::core::states::{AppState, RunState};
use project_x::world_gen::WorldGenPlugin;
use project_x::world_gen::api::{DescendRequested, TravelRequested};

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Floor layout demo".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((CorePlugin, BaseContentPlugin, WorldGenPlugin))
    .insert_resource(ClearColor(Color::srgb(0.04, 0.04, 0.07)))
    .insert_resource(Orbit {
        yaw: 0.8,
        pitch: 55f32.to_radians(),
        distance: 90.0,
    })
    .insert_state(AppState::InRun)
    .add_systems(Startup, setup)
    .add_systems(OnEnter(AppState::CharacterSelect), back_into_the_run)
    .add_systems(
        Update,
        (
            start_on_floor.run_if(resource_exists::<RunState>),
            floor_keys,
            camera_keys,
            update_camera,
            draw_floor,
            update_text,
            screenshot_and_quit,
        ),
    );
    if std::env::var("DEMO_BIOMES").map_or(true, |v| v != "0") {
        add_demo_biomes(&mut app);
    }
    app.run();
}

/// Where the demo monster lives: both demo biomes, from floor 1.
const DEMO_HABITATS: &[Habitat] = &[
    Habitat {
        biome: BiomeId("demo_peaks"),
        from_depth: 1,
        weight: 1,
    },
    Habitat {
        biome: BiomeId("demo_rift"),
        from_depth: 1,
        weight: 1,
    },
];

/// Biomes with the barriers the base game doesn't use yet, plus one monster living there (a copy
/// of a base-game monster): content validation wants every biome to have monsters.
fn add_demo_biomes(app: &mut App) {
    let monster = app
        .world()
        .resource::<Registry<MonsterDef>>()
        .iter()
        .find(|m| m.rank == MonsterRank::Normal)
        .cloned();
    if let Some(monster) = monster {
        app.register_content(MonsterDef {
            id: MonsterId("demo_wanderer"),
            habitats: DEMO_HABITATS,
            ..monster
        });
    }
    let peaks = LayoutRules {
        height_levels: (3, 5),
        ..LayoutRules::DEFAULT
    };
    let rift = LayoutRules {
        generator: "caverns",
        chasms: 0.12,
        ..LayoutRules::DEFAULT
    };
    for (id, name, barrier, color, layout) in [
        (
            "demo_peaks",
            "Demo Peaks",
            Barrier::Cliff,
            Color::srgb(0.6, 0.6, 0.55),
            peaks,
        ),
        (
            "demo_rift",
            "Demo Rift",
            Barrier::Chasm,
            Color::srgb(0.5, 0.4, 0.6),
            rift,
        ),
    ] {
        app.register_content(BiomeDef {
            id: BiomeId(id),
            name,
            min_depth: 1,
            max_depth: None,
            weight: 1,
            floor_color: color,
            wall_color: Color::BLACK,
            block_set: "models/terrain_blocks.glb",
            barrier,
            layout,
            terrain_style: "ruins",
            music: None,
            ambience: None,
            ground_footstep: None,
            arena_only: false,
        });
    }
}

#[derive(Resource)]
struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

#[derive(Component)]
struct InfoText;

fn setup(mut commands: Commands) {
    commands.spawn((Camera3d::default(), Transform::default()));
    commands.spawn((
        InfoText,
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

/// `R` goes through `CharacterSelect` (where `core` rolls a new run) and straight back.
fn back_into_the_run(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::InRun);
}

/// `FLOOR=n`: travel there once the first floor is built.
fn start_on_floor(
    mut done: Local<bool>,
    mut run: ResMut<RunState>,
    mut travel: MessageWriter<TravelRequested>,
) {
    if *done {
        return;
    }
    *done = true;
    let depth = std::env::var("FLOOR").ok().and_then(|f| f.parse().ok());
    let biome = std::env::var("BIOME").ok();
    if let (Some(depth), Some(biome)) = (depth, &biome)
        && let Some(floor) = run.plan.floors.get_mut(depth as usize)
    {
        // `BiomeId` wants a `&'static str`; leaking one small string in a demo is fine.
        floor.biome = Some(BiomeId(Box::leak(biome.clone().into_boxed_str())));
    }
    if let Some(depth) = depth {
        travel.write(TravelRequested { depth });
    }
}

/// Floor keys: next, previous, next biome, new run.
fn floor_keys(
    keys: Res<ButtonInput<KeyCode>>,
    run: Option<ResMut<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    mut descend: MessageWriter<DescendRequested>,
    mut travel: MessageWriter<TravelRequested>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyN) {
        descend.write(DescendRequested);
    }
    let Some(mut run) = run else { return };
    if keys.just_pressed(KeyCode::KeyP) {
        travel.write(TravelRequested {
            depth: run.depth.saturating_sub(1),
        });
    }
    if keys.just_pressed(KeyCode::KeyB) {
        // Swap this floor's biome in the plan for the next registered one (the arena too),
        // then rebuild the floor: same seed, different rules.
        let depth = run.depth;
        let all: Vec<BiomeId> = biomes.iter().map(|b| b.id).collect();
        if let Some(floor) = run.plan.floors.get_mut(depth as usize)
            && !all.is_empty()
        {
            let current = floor.biome.and_then(|b| all.iter().position(|&id| id == b));
            floor.biome = Some(all[current.map_or(0, |i| (i + 1) % all.len())]);
            travel.write(TravelRequested { depth });
        }
    }
    if keys.just_pressed(KeyCode::KeyR) {
        next.set(AppState::CharacterSelect);
    }
}

/// Camera keys: arrows orbit and tilt, the wheel zooms.
fn camera_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut wheel: MessageReader<MouseWheel>,
    mut orbit: ResMut<Orbit>,
) {
    let axis = |plus: KeyCode, minus: KeyCode| {
        keys.pressed(plus) as i32 as f32 - keys.pressed(minus) as i32 as f32
    };
    orbit.yaw += axis(KeyCode::ArrowRight, KeyCode::ArrowLeft) * time.delta_secs();
    orbit.pitch = (orbit.pitch + axis(KeyCode::ArrowUp, KeyCode::ArrowDown) * time.delta_secs())
        .clamp(15f32.to_radians(), 89f32.to_radians());
    for event in wheel.read() {
        orbit.distance = (orbit.distance - event.y * 4.0).clamp(15.0, 200.0);
    }
}

fn update_camera(orbit: Res<Orbit>, mut camera: Query<&mut Transform, With<Camera3d>>) {
    let offset = Vec3::new(
        orbit.yaw.cos() * orbit.pitch.cos(),
        orbit.pitch.sin(),
        orbit.yaw.sin() * orbit.pitch.cos(),
    ) * orbit.distance;
    for mut transform in &mut camera {
        *transform = Transform::from_translation(offset).looking_at(Vec3::ZERO, Vec3::Y);
    }
}

fn terrain_color(terrain: Terrain) -> Color {
    match terrain {
        Terrain::Void => Color::srgb(0.15, 0.15, 0.2),
        Terrain::Ground => Color::srgb(0.45, 0.7, 0.35),
        Terrain::Ramp => Color::srgb(0.95, 0.85, 0.3),
        Terrain::ShallowLiquid => Color::srgb(0.45, 0.8, 0.95),
        Terrain::Liquid => Color::srgb(0.15, 0.35, 0.95),
        Terrain::Bridge => Color::srgb(0.65, 0.4, 0.2),
        Terrain::Wall => Color::srgb(0.55, 0.55, 0.6),
        Terrain::SecretWall => Color::srgb(0.9, 0.3, 0.9),
        Terrain::LockedDoor => Color::srgb(1.0, 0.5, 0.0),
        Terrain::StairsDown => Color::srgb(1.0, 0.2, 0.8),
    }
}

/// Grey for low ground, orange for high (no blue, so water stands out).
fn height_color(height: u8) -> Color {
    let t = (height as f32 / 5.0).min(1.0);
    Color::srgb(0.4 + 0.6 * t, 0.42 + 0.2 * t, 0.45 - 0.3 * t)
}

/// A flat circle lying on the ground.
fn on_ground(position: Vec3) -> Isometry3d {
    Isometry3d::new(
        position + Vec3::Y * 0.05,
        Quat::from_rotation_arc(Vec3::Z, Vec3::Y),
    )
}

fn draw_floor(
    grid: Option<Res<FloorGrid>>,
    monsters: Res<Registry<MonsterDef>>,
    mut gizmos: Gizmos,
) {
    let Some(grid) = grid else { return };
    for id in grid.ids() {
        let point = grid.point(id);
        let position = grid.world_pos(id);
        if point.terrain == Terrain::Void {
            continue;
        }
        let radius = match point.terrain {
            Terrain::Ground => 0.25,
            Terrain::Liquid | Terrain::ShallowLiquid | Terrain::Bridge => 0.6,
            _ => 0.5,
        };
        gizmos.circle(on_ground(position), radius, terrain_color(point.terrain));
        if point.terrain.blocks_sight() {
            // Walls stand up, so they're easy to tell apart from ground.
            gizmos.line(
                position,
                position + Vec3::Y * 1.2,
                terrain_color(point.terrain),
            );
        }
        for &other in &grid.neighbors[id.index()] {
            let neighbour = grid.point(other);
            let both_solid = neighbour.terrain != Terrain::Void;
            if other > id && both_solid && neighbour.height == point.height {
                gizmos.line(position, grid.world_pos(other), height_color(point.height));
            } else if other > id && grid.can_step(id, other) {
                // A ramp step between two levels.
                gizmos.line(
                    position,
                    grid.world_pos(other),
                    terrain_color(Terrain::Ramp),
                );
            }
        }
    }

    for spawn in &grid.spawns {
        let at = grid.world_pos(spawn.point) + Vec3::Y * 0.6;
        let (color, size) = match spawn.kind {
            SpawnKind::PlayerStart => (Color::WHITE, 0.8),
            SpawnKind::Monster(id) => match monsters.get(id).map(|m| m.rank) {
                Some(MonsterRank::Boss) => (Color::srgb(1.0, 0.0, 0.0), 1.6),
                Some(MonsterRank::MiniBoss) => (Color::srgb(1.0, 0.2, 0.2), 1.1),
                Some(MonsterRank::Critter) => (Color::srgb(0.9, 0.7, 0.6), 0.35),
                _ => (Color::srgb(0.9, 0.15, 0.15), 0.5),
            },
            SpawnKind::Chest { locked: false } => (Color::srgb(1.0, 0.9, 0.1), 0.5),
            SpawnKind::Chest { locked: true } => (Color::srgb(1.0, 0.55, 0.0), 0.6),
            SpawnKind::Key(KeyKind::Iron) => (Color::srgb(0.2, 1.0, 1.0), 0.5),
            SpawnKind::Key(_) => (Color::srgb(0.6, 1.0, 1.0), 0.5),
            SpawnKind::Station { quality, .. } => (
                Color::srgb(0.7, 0.3, 1.0),
                if quality == StationQuality::City {
                    0.7
                } else {
                    0.5
                },
            ),
            SpawnKind::Npc(_) => (Color::srgb(0.2, 0.95, 0.4), 0.7),
            SpawnKind::Gatherable(_) => (Color::srgb(0.6, 1.0, 0.2), 0.3),
        };
        gizmos.sphere(at, size * 0.5, color);
        gizmos.cross(at, size, color);
    }
    for stairs in grid.points_with(Terrain::StairsDown) {
        let at = grid.world_pos(stairs);
        gizmos.line(at, at + Vec3::Y * 4.0, terrain_color(Terrain::StairsDown));
    }
}

fn update_text(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    rng: Option<Res<RunRng>>,
    biomes: Res<Registry<BiomeDef>>,
    monsters: Res<Registry<MonsterDef>>,
    mut text: Single<&mut Text, With<InfoText>>,
) {
    let (Some(grid), Some(run), Some(rng)) = (grid, run, rng) else {
        return;
    };
    if !grid.is_changed() && !run.is_changed() {
        return;
    }
    let plan = run.plan.floor(grid.depth);
    let biome = plan
        .and_then(|f| f.biome)
        .and_then(|b| biomes.get(b))
        .map_or("-".to_string(), |b| {
            format!(
                "{}  ({} style, {:?} barrier)",
                b.name, b.layout.generator, b.barrier
            )
        });
    let name = |id| monsters.get(id).map_or("?", |m: &MonsterDef| m.name);
    let mut lines = vec![
        format!(
            "Seed {}  |  floor {} of {}  |  {:?}",
            rng.seed(),
            grid.depth,
            run.plan.total_floors,
            plan.map(|f| f.kind)
        ),
        format!("Biome: {biome}"),
    ];
    if let Some(boss) = plan.and_then(|f| f.boss) {
        lines.push(format!("Boss: {}", name(boss)));
    }
    if let Some(mini_boss) = plan.and_then(|f| f.mini_boss) {
        lines.push(format!("Mini-boss: {}", name(mini_boss)));
    }
    let count = |wanted: &dyn Fn(&SpawnKind) -> bool| {
        grid.spawns.iter().filter(|s| wanted(&s.kind)).count()
    };
    let walkable = grid.ids().filter(|&p| grid.is_walkable(p)).count();
    lines.push(format!(
        "{} points ({walkable} walkable), {} spawns: {} monsters, {} chests, {} keys, {} stations, {} NPCs, {} plants",
        grid.len(),
        grid.spawns.len(),
        count(&|k| matches!(k, SpawnKind::Monster(_))),
        count(&|k| matches!(k, SpawnKind::Chest { .. })),
        count(&|k| matches!(k, SpawnKind::Key(_))),
        count(&|k| matches!(k, SpawnKind::Station { .. })),
        count(&|k| matches!(k, SpawnKind::Npc(_))),
        count(&|k| matches!(k, SpawnKind::Gatherable(_))),
    ));
    lines.push(format!(
        "Doors: {} locked, {} secret",
        grid.points_with(Terrain::LockedDoor).count(),
        grid.points_with(Terrain::SecretWall).count()
    ));
    lines.push(String::new());
    lines.push(
        "Dots: green ground, yellow ramp, blue liquid, light blue ford, brown bridge,".into(),
    );
    lines.push("grey wall, orange locked door, pink secret wall, magenta stairs".into());
    lines.push(
        "N next floor  P previous  B next biome  R new seed  arrows orbit/tilt  wheel zoom".into(),
    );
    text.0 = lines.join("\n");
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
        90 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        150 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
