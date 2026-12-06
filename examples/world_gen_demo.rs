//! Floor layout demo: walks through a tower's floors, drawn with gizmos (no meshes).
//!
//! `cargo run --example world_gen_demo`
//!
//! Keys: `N` next floor (sends `DescendRequested`, like the stairs), `P` previous floor
//! (`TravelRequested`), `B` cycle the shown floor's biome (same seed, so you see what each
//! biome's layout rules do with it), `H` flatten every biome (no height levels) and back, `R`
//! new run (new seed), `Left`/`Right` orbit, `Up`/`Down` tilt, mouse wheel zoom.
//!
//! What you see:
//! - the floor as a map mesh: islands in their separator (deep liquid, rock or void), terraced
//!   heights (higher ground is lighter and raised), bridges (brown) and fords (light blue)
//!   between the islands;
//! - one dot per floor point (except the abyss and deep liquid), coloured by terrain (legend on
//!   screen), at its height;
//! - grid lines between neighbours on the same level, coloured by height (grey low → orange
//!   high); a level change without a ramp (a cliff) has no line;
//! - **rooms**: a ring on every point of the room's outline and a big ring at its centre, in
//!   the colour of the room's role (legend on screen);
//! - **walkways**: thick white lines along the paths between rooms (bridges and fords too);
//! - spawns as crosses and spheres: player start (white), monsters (red, mini-boss and boss
//!   big), chests (yellow, gold-locked: orange), keys (cyan), stations (purple), NPCs (green),
//!   plants (lime); the stairs are a magenta pole.
//!
//! `SEED=42` replays a tower; `FLOOR=10` starts on that floor; `BIOME=frost_caverns` (with
//! `FLOOR=`) gives that floor another biome; `FLAT=1` starts with every biome flat;
//! `SCREENSHOT=out.png` saves a screenshot and quits.

use bevy::asset::RenderAssetUsages;
use bevy::input::mouse::MouseWheel;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::content::BaseContentPlugin;
use project_x::core::CorePlugin;
use project_x::core::biomes::BiomeDef;
use project_x::core::grid::{FloorGrid, LAYER_HEIGHT, PointId, SpawnKind, StationQuality, Terrain};
use project_x::core::ids::BiomeId;
use project_x::core::items::KeyKind;
use project_x::core::monsters::{MonsterDef, MonsterRank};
use project_x::core::registry::Registry;
use project_x::core::rng::RunRng;
use project_x::core::states::{AppState, RunState};
use project_x::world_gen::WorldGenPlugin;
use project_x::world_gen::api::{DescendRequested, FloorLayout, RoomRole, TravelRequested};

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
        yaw: 1.2,
        pitch: 70f32.to_radians(),
        distance: 85.0,
    })
    .insert_state(AppState::InRun)
    .add_systems(Startup, setup)
    .add_systems(OnEnter(AppState::CharacterSelect), back_into_the_run)
    .add_systems(
        Update,
        (
            start_on_floor.run_if(resource_exists::<RunState>),
            floor_keys,
            heights_key,
            camera_keys,
            update_camera,
            draw_floor,
            build_map_mesh,
            update_text,
            screenshot_and_quit,
        ),
    );
    let mut flat = Flat::default();
    if std::env::var("FLAT").is_ok_and(|v| v != "0") {
        toggle_flat(app.world_mut(), &mut flat);
    }
    app.insert_resource(flat);
    app.run();
}

/// Is every biome flattened (`H`)? `levels` keeps each biome's own height levels, to switch
/// back.
#[derive(Resource, Default)]
struct Flat {
    on: bool,
    levels: Vec<(BiomeId, (u8, u8))>,
}

/// Switches every biome between flat (no height levels) and its own levels. Registries can't
/// change a definition in place, so this builds a new biome registry and swaps it in.
fn toggle_flat(world: &mut World, flat: &mut Flat) {
    flat.on = !flat.on;
    let old = world.resource::<Registry<BiomeDef>>();
    if flat.levels.is_empty() {
        flat.levels = old.iter().map(|b| (b.id, b.layout.height_levels)).collect();
    }
    let mut new = Registry::<BiomeDef>::default();
    for biome in old.iter() {
        let mut biome = biome.clone();
        let own = flat
            .levels
            .iter()
            .find(|(id, _)| *id == biome.id)
            .map_or((0, 0), |&(_, levels)| levels);
        biome.layout.height_levels = if flat.on { (0, 0) } else { own };
        new.register(biome);
    }
    world.insert_resource(new);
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
            font_size: FontSize::Px(13.0),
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

/// `H`: flatten every biome or give back its levels, then rebuild the shown floor. An exclusive system (`&mut World`),
/// because it swaps a whole registry.
fn heights_key(world: &mut World) {
    if !world
        .resource::<ButtonInput<KeyCode>>()
        .just_pressed(KeyCode::KeyH)
    {
        return;
    }
    let Some(depth) = world.get_resource::<RunState>().map(|r| r.depth) else {
        return;
    };
    world.resource_scope(|world, mut flat: Mut<Flat>| {
        toggle_flat(world, &mut flat);
    });
    world.write_message(TravelRequested { depth });
}

/// The floor drawn as one flat-coloured mesh (a "map"): every quad of the grid, its corners
/// coloured by their terrain, walls raised. Rebuilt whenever the floor changes; the camera
/// zooms out to fit the floor.
#[derive(Component)]
struct MapMesh;

fn build_map_mesh(
    grid: Option<Res<FloorGrid>>,
    old: Query<Entity, With<MapMesh>>,
    mut orbit: ResMut<Orbit>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(grid) = grid else { return };
    if !grid.is_changed() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let (mut positions, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for quad in &grid.quads {
        if quad.iter().all(|&c| grid.terrain(c) == Terrain::Void) {
            continue;
        }
        let first = positions.len() as u32;
        for &corner in quad {
            let point = grid.point(corner);
            let raise = if point.terrain.blocks_sight() {
                1.0
            } else {
                0.0
            };
            let y = if point.terrain == Terrain::Void {
                -1.0
            } else {
                point.height as f32 * LAYER_HEIGHT + raise
            };
            positions.push([point.pos.x, y - 0.3, point.pos.y]);
            // Higher ground is drawn lighter, so terraces show from above.
            let lift = 1.0 + 0.45 * point.height as f32;
            let color = map_color(point.terrain).to_linear();
            colors.push([color.red * lift, color.green * lift, color.blue * lift, 1.0]);
        }
        indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        MapMesh,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
    ));
    let reach = grid
        .points
        .iter()
        .map(|p| p.pos.length())
        .fold(0.0, f32::max);
    orbit.distance = (reach * 2.0).clamp(40.0, 200.0);
}

/// Softer terrain colours for the map mesh (the dots use the brighter `terrain_color`).
fn map_color(terrain: Terrain) -> Color {
    match terrain {
        Terrain::Void => Color::srgb(0.05, 0.05, 0.09),
        Terrain::Ground => Color::srgb(0.32, 0.5, 0.28),
        Terrain::Ramp => Color::srgb(0.7, 0.62, 0.3),
        Terrain::ShallowLiquid => Color::srgb(0.35, 0.65, 0.8),
        Terrain::Liquid => Color::srgb(0.12, 0.3, 0.7),
        Terrain::Bridge => Color::srgb(0.55, 0.35, 0.18),
        Terrain::Wall => Color::srgb(0.5, 0.5, 0.52),
        Terrain::SecretWall => Color::srgb(0.85, 0.45, 0.85),
        Terrain::LockedDoor => Color::srgb(1.0, 0.5, 0.0),
        Terrain::OpenDoor => Color::srgb(0.8, 0.6, 0.3),
        Terrain::StairsDown => Color::srgb(1.0, 0.2, 0.8),
        Terrain::BuildingWall => Color::srgb(0.45, 0.32, 0.22),
        Terrain::Furniture => Color::srgb(0.4, 0.3, 0.2),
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
        Terrain::OpenDoor => Color::srgb(0.9, 0.7, 0.4),
        Terrain::StairsDown => Color::srgb(1.0, 0.2, 0.8),
        Terrain::BuildingWall => Color::srgb(0.75, 0.45, 0.2),
        Terrain::Furniture => Color::srgb(0.6, 0.4, 0.15),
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

fn role_color(role: RoomRole) -> Color {
    match role {
        RoomRole::Start => Color::WHITE,
        RoomRole::Stairs => Color::srgb(1.0, 0.2, 0.8),
        RoomRole::Treasure => Color::srgb(1.0, 0.85, 0.1),
        RoomRole::Locked => Color::srgb(1.0, 0.5, 0.0),
        RoomRole::Secret => Color::srgb(1.0, 0.65, 0.75),
        RoomRole::Lair => Color::srgb(0.95, 0.15, 0.15),
        RoomRole::Station => Color::srgb(0.6, 0.35, 1.0),
        RoomRole::Plain => Color::srgb(0.2, 0.8, 0.8),
        RoomRole::Arena => Color::srgb(0.6, 0.0, 0.0),
        RoomRole::Town => Color::srgb(0.3, 0.9, 0.4),
    }
}

/// Rooms (outline and centre rings in their role's colour) and walkways (white lines).
fn draw_layout(grid: &FloorGrid, layout: &FloorLayout, gizmos: &mut Gizmos) {
    for room in &layout.rooms {
        if room.role == RoomRole::Town {
            continue; // the whole hand-made floor: nothing to outline
        }
        let color = role_color(room.role);
        let inside = |p: &PointId| room.points.contains(p);
        for &p in &room.points {
            let on_outline = grid.neighbors[p.index()].iter().any(|n| !inside(n));
            if on_outline {
                gizmos.circle(on_ground(grid.world_pos(p) + Vec3::Y * 0.1), 0.8, color);
            }
        }
        let centre = grid.world_pos(room.centre) + Vec3::Y * 0.15;
        gizmos.circle(on_ground(centre), 2.2, color);
        gizmos.circle(on_ground(centre), 2.0, color);
    }
    // Buildings: their outline (orange: kept, brown: abandoned), a cross on the doorway.
    for building in &layout.structures {
        let color = if building.kept {
            Color::srgb(1.0, 0.6, 0.15)
        } else {
            Color::srgb(0.6, 0.4, 0.25)
        };
        let y = Vec3::Y * (building.level as f32 * LAYER_HEIGHT + 0.6);
        // The outline points lie on the walls: their extent in the building's space is its box.
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for &p in &building.outline {
            let l = building.to_local(grid.point(p).pos);
            (lo, hi) = (lo.min(l), hi.max(l));
        }
        let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)].map(|l| {
            let w = building.to_world(l);
            Vec3::new(w.x, 0.0, w.y) + y
        });
        for i in 0..4 {
            gizmos.line(corners[i], corners[(i + 1) % 4], color);
            gizmos.line(
                corners[i] + Vec3::Y * 0.1,
                corners[(i + 1) % 4] + Vec3::Y * 0.1,
                color,
            );
        }
        gizmos.cross(grid.world_pos(building.door) + y, 1.2, color);
    }
    let walkway = |p: PointId| layout.walkways.binary_search(&p).is_ok();
    for &p in &layout.walkways {
        for &q in &grid.neighbors[p.index()] {
            if q > p && walkway(q) && grid.can_step(p, q) {
                let lift = Vec3::Y * 0.3;
                let (a, b) = (grid.world_pos(p) + lift, grid.world_pos(q) + lift);
                gizmos.line(a, b, Color::WHITE);
                gizmos.line(a + Vec3::Y * 0.05, b + Vec3::Y * 0.05, Color::WHITE);
            }
        }
    }
}

fn draw_floor(
    grid: Option<Res<FloorGrid>>,
    layout: Option<Res<FloorLayout>>,
    monsters: Res<Registry<MonsterDef>>,
    mut gizmos: Gizmos,
) {
    let Some(grid) = grid else { return };
    if let Some(layout) = layout {
        draw_layout(&grid, &layout, &mut gizmos);
    }
    for id in grid.ids() {
        let point = grid.point(id);
        let position = grid.world_pos(id);
        // The abyss and the deep liquid (the sea) are left to the map mesh: dots there would
        // hide the islands.
        if matches!(point.terrain, Terrain::Void | Terrain::Liquid) {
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
            let both_solid = !matches!(neighbour.terrain, Terrain::Void | Terrain::Liquid);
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

// Bevy systems often take many parameters; that's fine here.
#[allow(clippy::too_many_arguments)]
fn update_text(
    grid: Option<Res<FloorGrid>>,
    layout: Option<Res<FloorLayout>>,
    flat: Res<Flat>,
    run: Option<Res<RunState>>,
    rng: Option<Res<RunRng>>,
    biomes: Res<Registry<BiomeDef>>,
    monsters: Res<Registry<MonsterDef>>,
    mut text: Single<&mut Text, With<InfoText>>,
) {
    let (Some(grid), Some(run), Some(rng)) = (grid, run, rng) else {
        return;
    };
    if !grid.is_changed() && !run.is_changed() && !flat.is_changed() {
        return;
    }
    let plan = run.plan.floor(grid.depth);
    let biome = plan
        .and_then(|f| f.biome)
        .and_then(|b| biomes.get(b))
        .map_or("-".to_string(), |b| {
            let l = &b.layout;
            format!(
                "{}  (separator {:?}, sea level {:.2}, rooms {:?}, rivers {:.2}, chasms {:.2}, rock {:.2}, room walls {:.2}, heights {:?} at power {:.1})",
                b.name,
                l.separator,
                l.land_threshold,
                l.rooms,
                l.liquid,
                l.chasms,
                l.rock,
                l.room_walls,
                l.height_levels,
                l.height_power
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
    if let Some(layout) = layout {
        let roles: Vec<String> = layout
            .rooms
            .iter()
            .map(|r| format!("{:?}", r.role))
            .collect();
        lines.push(format!(
            "{} rooms: {}  |  {} walkway points",
            layout.rooms.len(),
            roles.join(", "),
            layout.walkways.len()
        ));
        let buildings: Vec<String> = layout
            .structures
            .iter()
            .map(|s| format!("{} ({} inside)", s.id, s.inside.len()))
            .collect();
        lines.push(format!("Buildings: {}", buildings.join(", ")));
    }
    lines.push(format!(
        "Bridge points: {}, ford points: {}, ramps: {}, highest level: {}",
        grid.points_with(Terrain::Bridge).count(),
        grid.points_with(Terrain::ShallowLiquid).count(),
        grid.points_with(Terrain::Ramp).count(),
        grid.points.iter().map(|p| p.height).max().unwrap_or(0),
    ));
    lines.push(format!(
        "Heights: {}",
        if flat.on {
            "flat (H for each biome's own)"
        } else {
            "each biome's own (H to flatten)"
        }
    ));
    lines.push(String::new());
    lines.push(
        "Dots: green ground, yellow ramp, blue liquid, light blue ford, brown bridge,".into(),
    );
    lines.push(
        "grey wall, orange locked door, pink secret wall, magenta stairs, brown building wall"
            .into(),
    );
    lines.push(
        "Rooms: white start, magenta stairs, yellow treasure, orange locked, light pink secret,"
            .into(),
    );
    lines
        .push("red lair, purple station, teal plain, dark red arena. White lines: walkways".into());
    lines.push("Buildings: orange outline kept, brown abandoned, cross = doorway".into());
    lines.push(
        "N next floor  P previous  B next biome  H flatten  R new seed  arrows orbit/tilt  wheel zoom".into(),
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
