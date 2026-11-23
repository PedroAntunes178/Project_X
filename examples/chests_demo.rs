//! Chests demo: chests, a Gold-Key chest, a locked room with its Iron Key, and the hub stairs
//! that need the Tower Key.
//!
//! `cargo run --example chests_demo`
//!
//! Everything here is the real game code: the floor goes through `FloorGenerated`, so the
//! chests module spawns chests, keys and padlocks from the floor's spawn points; the player
//! module walks and clicks; inventory fills the bag; animation pops the loot out. The demo only
//! builds the floor by hand (doing what `world_gen` does with `FloorMemory`) and adds a HUD.
//!
//! Controls:
//! - Click a chest to open it, click loot or a key to pick it up, click the padlock on the
//!   door (east wall) to unlock it, click the stairs (north-east) to go down.
//! - `R`: rebuild the floor with the same `FloorMemory` (as when you come back): opened chests
//!   stay empty, taken keys stay taken, the door stays open.
//! - `C`: forget this floor's memory and rebuild: everything is back.
//! - `D`: next demo depth (0 → 3 → 8): deeper chests hold richer loot. Floor 0's stairs need
//!   the Tower Key.
//! - `T`: get a Tower Key. `G`: get a Gold Key.
//!
//! Same seed, same chests: `SEED=5 cargo run --example chests_demo` always holds the same loot.
//!
//! `SCREENSHOT=out.png cargo run --example chests_demo` opens the nearest chest by itself, saves a
//! screenshot, rebuilds the floor, logs what's there and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::animation::AnimationPlugin;
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::chests::ChestsPlugin;
use project_x::chests::api::{Chest, DoorUnlocked, Emptied, KeyNeeded, Loot, Opened, Padlock};
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::{STAIRS_DOWN, VERDANT_RUINS};
use project_x::content::items::{GOLD_KEY, TOWER_KEY};
use project_x::core::CorePlugin;
use project_x::core::components::{FloorPos, Interactable, Model, Player};
use project_x::core::grid::{FloorGrid, Spawn, SpawnKind, Terrain};
use project_x::core::items::{Gold, Inventory, ItemDef, KeyKind};
use project_x::core::messages::{FloorGenerated, GoldGained, ItemGained, MoveToIntent};
use project_x::core::registry::Registry;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::inventory::InventoryPlugin;
use project_x::player::{PendingInteraction, PlayerPlugin, api::PlayerInputSystems};
use project_x::progression::ProgressionPlugin;
use project_x::terrain::TerrainPlugin;
use project_x::world_gen::api::{DescendRequested, Stairs};

const COLUMNS: u32 = 23;
const ROWS: u32 = 15;
/// The depths `D` cycles through.
const DEPTHS: [u32; 3] = [0, 3, 8];
/// The east room's wall column and the door in it.
const WALL_X: u32 = 15;
const DOOR: (u32, u32) = (15, 7);
const STAIRS: (u32, u32) = (20, 13);

const HELP: &str = "\
Click: chests, loot, keys, the padlock (east wall), the stairs (north-east)   Scroll: zoom
R: rebuild floor (same memory)   C: forget this floor + rebuild   D: next depth   T: Tower Key   G: Gold Key";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            ProgressionPlugin,
            InventoryPlugin,
            AnimationPlugin,
            ChestsPlugin,
        ))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .init_resource::<EventLog>()
        .init_resource::<DemoDepth>()
        // `insert_state` runs `OnEnter(InRun)` before `Startup`, where core rolls the run
        // (`RunState`), so the floor is built in `PostStartup`.
        .add_systems(PostStartup, start_floor)
        .add_systems(OnEnter(AppState::InRun), spawn_hud)
        .add_systems(
            Update,
            (
                keys,
                log_events,
                update_hud,
                scripted_screenshot.before(PlayerInputSystems),
            ),
        )
        .run();
}

#[derive(Resource, Default)]
struct EventLog(Vec<String>);

impl EventLog {
    fn push(&mut self, line: String) {
        info!("{line}");
        self.0.push(line);
        if self.0.len() > 10 {
            self.0.remove(0);
        }
    }
}

/// Index into `DEPTHS`.
#[derive(Resource, Default)]
struct DemoDepth(usize);

impl DemoDepth {
    fn depth(&self) -> u32 {
        DEPTHS[self.0 % DEPTHS.len()]
    }
}

#[derive(Component)]
struct Hud;

/// A meadow with a walled room in the east (locked door at `DOOR`):
///
/// ```text
///  north   . . . . . . . . . . . . . . . # . . . . > . .     > stairs
///          . . C . . . . . . . . . . . . # . . . . . . .     C chest, G Gold-Key chest
///          . . . . . . . . G . . . . . . D . . R . . . .     R chest in the locked room
///          . . . . . I . . . . . . . . . # . . . . . . .     I Iron Key, g Gold Key
///          . . . C . . . . g . . . . C . # . . . . . . .
///  south   . . . . . . . . . . @ . . . . # . . . . . . .     @ start
/// ```
fn demo_grid(depth: u32) -> FloorGrid {
    let mut grid = FloorGrid::lattice(depth, COLUMNS, ROWS);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 0..ROWS {
        for x in 0..COLUMNS {
            grid.point_mut(id(x, z)).terrain = match (x, z) {
                DOOR => Terrain::LockedDoor,
                STAIRS => Terrain::StairsDown,
                (WALL_X, _) => Terrain::Wall,
                _ => Terrain::Ground,
            };
        }
    }
    for (x, z, kind) in [
        (10, 1, SpawnKind::PlayerStart),
        (3, 3, SpawnKind::Chest { locked: false }),
        (13, 3, SpawnKind::Chest { locked: false }),
        (2, 11, SpawnKind::Chest { locked: false }),
        (8, 8, SpawnKind::Chest { locked: true }),
        (18, 7, SpawnKind::Chest { locked: false }),
        (5, 6, SpawnKind::Key(KeyKind::Iron)),
        (8, 3, SpawnKind::Key(KeyKind::Gold)),
    ] {
        grid.spawns.push(Spawn {
            point: id(x, z),
            kind,
        });
    }
    grid.finish();
    grid
}

/// What `world_gen` does on every floor change: build the floor, re-open what the player
/// opened before (`FloorMemory::opened_points`), spawn the stairs, announce it.
fn build_floor(
    commands: &mut Commands,
    run: &mut RunState,
    depth: u32,
    old_stairs: impl Iterator<Item = Entity>,
    floors: &mut MessageWriter<FloorGenerated>,
) {
    run.depth = depth;
    let floor = &mut run.plan.floors[depth as usize];
    floor.kind = FloorKind::Normal;
    floor.biome = Some(VERDANT_RUINS);
    let mut grid = demo_grid(depth);
    if let Some(memory) = run.memory(depth) {
        for &point in &memory.opened_points {
            grid.point_mut(point).terrain = Terrain::Ground;
        }
    }
    for entity in old_stairs {
        commands.entity(entity).despawn();
    }
    let stairs = FloorGrid::lattice_id(COLUMNS, STAIRS.0, STAIRS.1);
    commands.spawn((
        Name::new("Stairs down"),
        Stairs,
        Interactable { radius: 2.0 },
        FloorPos(stairs),
        Model(STAIRS_DOWN),
        Transform::from_translation(grid.world_pos(stairs)),
        DespawnOnExit(AppState::InRun),
    ));
    commands.insert_resource(grid);
    floors.write(FloorGenerated { depth });
}

fn start_floor(
    mut commands: Commands,
    run: Option<ResMut<RunState>>,
    depth: Res<DemoDepth>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let Some(mut run) = run else {
        return; // not rolled yet (see `main`)
    };
    build_floor(
        &mut commands,
        &mut run,
        depth.depth(),
        std::iter::empty(),
        &mut floors,
    );
}

#[allow(clippy::too_many_arguments)]
fn keys(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut run: Option<ResMut<RunState>>,
    mut depth: ResMut<DemoDepth>,
    stairs: Query<Entity, With<Stairs>>,
    players: Query<Entity, With<Player>>,
    mut floors: MessageWriter<FloorGenerated>,
    mut gains: MessageWriter<ItemGained>,
    mut log: ResMut<EventLog>,
) {
    let Some(run) = run.as_deref_mut() else {
        return;
    };
    let mut rebuild = false;
    if keyboard.just_pressed(KeyCode::KeyR) {
        log.push("rebuilding the floor (same memory)".into());
        rebuild = true;
    }
    if keyboard.just_pressed(KeyCode::KeyC) {
        log.push("forgetting this floor, rebuilding".into());
        if let Some(memory) = run.memory_mut(depth.depth()) {
            *memory = default();
        }
        rebuild = true;
    }
    if keyboard.just_pressed(KeyCode::KeyD) {
        depth.0 = (depth.0 + 1) % DEPTHS.len();
        log.push(format!("now on floor {}", depth.depth()));
        rebuild = true;
    }
    if rebuild {
        build_floor(
            &mut commands,
            run,
            depth.depth(),
            stairs.iter(),
            &mut floors,
        );
    }
    for (key, item) in [(KeyCode::KeyT, TOWER_KEY), (KeyCode::KeyG, GOLD_KEY)] {
        if keyboard.just_pressed(key) {
            for player in &players {
                gains.write(ItemGained::stack(player, item, 1));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn log_events(
    mut items: MessageReader<ItemGained>,
    mut gold: MessageReader<GoldGained>,
    mut key_needed: MessageReader<KeyNeeded>,
    mut unlocked: MessageReader<DoorUnlocked>,
    mut descend: MessageReader<DescendRequested>,
    defs: Res<Registry<ItemDef>>,
    depth: Res<DemoDepth>,
    mut log: ResMut<EventLog>,
) {
    for gained in items.read() {
        let name = defs.get(gained.item).map_or("?", |d| d.name);
        let bound = gained
            .instance
            .as_ref()
            .and_then(|i| i.bound_floor)
            .map_or(String::new(), |floor| format!(" (floor {floor})"));
        log.push(format!("+{} {name}{bound}", gained.amount));
    }
    for gained in gold.read() {
        log.push(format!("+{} gold", gained.amount));
    }
    for needed in key_needed.read() {
        let what = match needed.key {
            KeyKind::Tower => "the Tower Key",
            KeyKind::Iron => "an Iron Key from this floor",
            KeyKind::Gold => "a Gold Key",
        };
        log.push(format!("Locked: you need {what}"));
    }
    for door in unlocked.read() {
        log.push(format!("Door at {:?} unlocked", door.point));
    }
    for _ in descend.read() {
        log.push(format!(
            "Down the stairs! (world_gen would now build floor {})",
            depth.depth() + 1
        ));
    }
}

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(8.0),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud(
    run: Option<Res<RunState>>,
    depth: Res<DemoDepth>,
    log: Res<EventLog>,
    defs: Res<Registry<ItemDef>>,
    players: Query<(&Inventory, &Gold), With<Player>>,
    chests: Query<(Has<Opened>, Has<Emptied>), With<Chest>>,
    padlocks: Query<(), With<Padlock>>,
    loot: Query<(), With<Loot>>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string(), String::new()];
    let depth = depth.depth();
    let memory = run.as_deref().and_then(|r| r.memory(depth));
    let closed = chests.iter().filter(|(o, e)| !o && !e).count();
    lines.push(format!(
        "Floor {depth}   closed chests: {closed}/{}   padlocks: {}   things on the ground: {}",
        chests.iter().count(),
        padlocks.iter().count(),
        loot.iter().count()
    ));
    lines.push(format!(
        "FloorMemory: used spawns {:?}   opened points {:?}",
        memory.map(|m| m.used_spawns.iter().collect::<Vec<_>>()),
        memory.map(|m| m.opened_points.iter().collect::<Vec<_>>())
    ));
    if let Ok((inventory, gold)) = players.single() {
        let bag: Vec<String> = inventory
            .slots
            .iter()
            .map(|slot| match slot {
                project_x::core::items::InventorySlot::Stack { item, amount } => {
                    format!("{} x{amount}", defs.get(*item).map_or("?", |d| d.name))
                }
                project_x::core::items::InventorySlot::Unique(instance) => {
                    let name = defs.get(instance.item).map_or("?", |d| d.name);
                    match instance.bound_floor {
                        Some(floor) => format!("{name} (floor {floor})"),
                        None => name.to_string(),
                    }
                }
            })
            .collect();
        lines.push(format!("Gold: {}   Bag: {}", gold.0, bag.join(", ")));
    }
    lines.push(String::new());
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=out.png`: walk to the nearest closed chest and open it (as if clicked), save a
/// screenshot, rebuild the floor with the same memory, log what's there and quit.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    mut step: Local<usize>,
    mut run: Option<ResMut<RunState>>,
    depth: Res<DemoDepth>,
    players: Query<(Entity, &Transform), With<Player>>,
    chests: Query<(Entity, &Transform, Has<Opened>, Has<Emptied>), With<Chest>>,
    stairs: Query<Entity, With<Stairs>>,
    mut floors: MessageWriter<FloorGenerated>,
    mut moves: MessageWriter<MoveToIntent>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 4] = [1.0, 6.0, 6.5, 7.5];
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    *step += 1;
    let Ok((player, player_transform)) = players.single() else {
        return;
    };
    match *step {
        1 => {
            // "Click" the nearest chest: the same two things the player module does.
            let here = player_transform.translation;
            let nearest = chests
                .iter()
                .filter(|(_, _, opened, emptied)| !opened && !emptied)
                .min_by(|a, b| {
                    let da = a.1.translation.distance_squared(here);
                    let db = b.1.translation.distance_squared(here);
                    da.total_cmp(&db)
                });
            if let Some((chest, transform, _, _)) = nearest {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: transform.translation,
                });
                commands
                    .entity(player)
                    .insert(PendingInteraction { target: chest });
            }
        }
        2 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        3 => {
            if let Some(run) = run.as_deref_mut() {
                build_floor(
                    &mut commands,
                    run,
                    depth.depth(),
                    stairs.iter(),
                    &mut floors,
                );
            }
        }
        _ => {
            let opened = chests.iter().filter(|(_, _, o, e)| *o || *e).count();
            info!(
                "after the rebuild: {} chests, {opened} of them empty",
                chests.iter().count()
            );
            exit.write(AppExit::Success);
        }
    }
}
