//! Enemies demo: a meadow with one of each monster, and the Stone Warden's arena behind it.
//!
//! `cargo run --example enemies_demo`
//!
//! Everything here is the real game code: the floor goes through `FloorGenerated`, so the
//! enemies module spawns the monsters from the floor's spawn points, the player module spawns
//! the player and moves everyone, combat resolves the fights and the terrain module draws the
//! floor. The demo only builds the floor by hand and adds a few keys.
//!
//! Controls:
//! - Click to walk, click a monster to attack it (you have a sword). Scroll to zoom.
//! - `S`: switch the boss slot (0 = first boss of a run: basic moveset; 1 = advanced: rock
//!   throws, a third phase with shockwaves) and restart the fight. Also applies to the Rat King.
//! - `R`: restart (respawn everything, same slot).
//! - `K`: knock 25% off the Stone Warden's health (to see its phases quickly).
//! - `H`: heal the player.
//!
//! What to look for: the Ruin Rat runs away from you; the Skeleton, Moss Slime, Rat Skeleton
//! and Golem chase you when they see you and give up when you run far enough; the Frost Slime
//! shoots and backs off when you get close; the Rat King calls Rat Skeletons at 2/3 and 1/3
//! health. The Warden waits in its arena (north, over the bridge): red discs are its slams
//! (and where boulders land), the rubble ring is a shockwave; the terraces left and right are
//! safe from shockwaves, the pillars block its throws.
//!
//! `SCREENSHOT=out.png cargo run --example enemies_demo` walks the player into the arena
//! (slot 1), knocks the Warden down to its last phase, saves a screenshot during the fight
//! and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::VERDANT_RUINS;
use project_x::content::items::SWORD_ITEM;
use project_x::content::monsters::{
    FROST_SLIME, GOLEM, MOSS_SLIME, RAT_KING, RAT_SKELETON, RUIN_RAT, SKELETON, STONE_WARDEN,
};
use project_x::core::CorePlugin;
use project_x::core::arena::{ArenaDef, ArenaLayout};
use project_x::core::components::{Dead, Health, Player};
use project_x::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};
use project_x::core::ids::MonsterId;
use project_x::core::items::{Equipment, ItemInstance};
use project_x::core::messages::{
    DamageKind, DamageRequested, EntityDied, FloorGenerated, GoldGained, ItemGained, MoveToIntent,
};
use project_x::core::registry::Registry;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::enemies::api::{BossPhase, Monster};
use project_x::enemies::{BossSlot, EnemiesPlugin};
use project_x::inventory::InventoryPlugin;
use project_x::player::{BaseMaxHealth, PlayerPlugin, api::PlayerInputSystems};
use project_x::progression::ProgressionPlugin;
use project_x::terrain::TerrainPlugin;

/// The demo floor pretends to be this deep (monster stats scale with it).
const DEPTH: u32 = 4;
/// The meadow is `COLUMNS × MEADOW_ROWS`; the arena is stamped north of it.
const COLUMNS: u32 = 31;
const MEADOW_ROWS: u32 = 17;
/// Column where the arena's left edge goes (it's 19 wide: centred).
const ARENA_X: u32 = 6;
/// Player health in the demo (sturdier than in the game, so there's time to watch).
const PLAYER_HEALTH: f32 = 400.0;

const HELP: &str = "\
Click: walk / attack   Scroll: zoom   S: switch boss slot + restart   R: restart
K: knock 25% off the Stone Warden   H: heal";

/// The meadow monsters: (monster, column, row).
const MEADOW: [(MonsterId, u32, u32); 7] = [
    (RUIN_RAT, 10, 4),
    (RAT_SKELETON, 24, 3),
    (MOSS_SLIME, 6, 10),
    (SKELETON, 25, 9),
    (FROST_SLIME, 4, 15),
    (GOLEM, 27, 15),
    (RAT_KING, 15, 12),
];

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            ProgressionPlugin,
            InventoryPlugin,
            CombatPlugin,
            EnemiesPlugin,
        ))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .insert_resource(ClearColor(Color::srgb(0.05, 0.05, 0.08)))
        .init_resource::<DemoSlot>()
        .init_resource::<EventLog>()
        // `insert_state` runs `OnEnter(InRun)` before `Startup`, where core rolls the run
        // (`RunState`): the first floor is built in `PostStartup`, later ones (after a death)
        // on entering the run again.
        .add_systems(PostStartup, start_floor)
        .add_systems(OnEnter(AppState::InRun), (start_floor, spawn_hud))
        .add_systems(
            Update,
            (
                equip_player,
                keys,
                log_events,
                update_hud,
                draw_health_bars,
                restart_after_death,
                scripted_screenshot.before(PlayerInputSystems),
            ),
        )
        .run();
}

/// The boss slot the demo is showing.
#[derive(Resource, Default)]
struct DemoSlot(u32);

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

#[derive(Component)]
struct Hud;

/// The demo floor: a meadow (south) with the Stone Warden's arena stamped north of it.
fn demo_grid(arena: &ArenaLayout) -> FloorGrid {
    let rows = MEADOW_ROWS + arena.rows;
    let mut grid = FloorGrid::lattice(DEPTH, COLUMNS, rows);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 0..MEADOW_ROWS {
        for x in 0..COLUMNS {
            // Round the meadow's corners off a little.
            let corner = (x.min(COLUMNS - 1 - x) + z.min(MEADOW_ROWS - 1 - z)) < 2;
            if !corner {
                grid.point_mut(id(x, z)).terrain = Terrain::Ground;
            }
        }
    }
    // The arena's row 0 holds its entrances: put it right next to the meadow's last row.
    for az in 0..arena.rows {
        for ax in 0..arena.width {
            let (terrain, height) = arena.get(ax, az);
            let point = grid.point_mut(id(ARENA_X + ax, MEADOW_ROWS + az));
            point.terrain = terrain;
            point.height = height;
        }
    }
    grid.spawns.push(Spawn {
        point: id(15, 2),
        kind: SpawnKind::PlayerStart,
    });
    for (monster, x, z) in MEADOW {
        grid.spawns.push(Spawn {
            point: id(x, z),
            kind: SpawnKind::Monster(monster),
        });
    }
    grid.spawns.push(Spawn {
        point: id(ARENA_X + arena.boss.x, MEADOW_ROWS + arena.boss.y),
        kind: SpawnKind::Monster(STONE_WARDEN),
    });
    grid.finish();
    grid
}

/// Builds the floor and announces it, like `world_gen` does in the game. The tower plan says
/// this depth is a Verdant Ruins boss floor (for the terrain's look and the boss slot).
fn start_floor(
    mut commands: Commands,
    arenas: Res<Registry<ArenaDef>>,
    run: Option<ResMut<RunState>>,
    slot: Res<DemoSlot>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let Some(mut run) = run else {
        return; // not rolled yet (see `main`)
    };
    let Some(arena) = arenas.get(STONE_WARDEN) else {
        error!("no arena for the Stone Warden");
        return;
    };
    let layout = ArenaLayout::parse(arena.layout).expect("the Stone Warden arena parses");
    run.depth = DEPTH;
    let floor = &mut run.plan.floors[DEPTH as usize];
    floor.kind = FloorKind::Boss;
    floor.biome = Some(VERDANT_RUINS);
    floor.boss = Some(STONE_WARDEN);
    floor.mini_boss = Some(RAT_KING);
    commands.insert_resource(demo_grid(&layout));
    restart(slot.0, Some(&mut run), &mut floors);
}

/// Sets the boss slot of the demo floor (Stone Warden and Rat King) and announces the floor
/// again: every module rebuilds it (monsters respawn, the player goes back to the start).
fn restart(slot: u32, run: Option<&mut RunState>, floors: &mut MessageWriter<FloorGenerated>) {
    if let Some(run) = run {
        let floor = &mut run.plan.floors[DEPTH as usize];
        floor.boss_slot = Some(slot);
        floor.mini_boss_slot = Some(slot);
        // Beaten bosses stay dead in the game; the demo wants them back on every restart.
        if let Some(memory) = run.memory_mut(DEPTH) {
            memory.used_spawns.clear();
        }
    }
    floors.write(FloorGenerated { depth: DEPTH });
}

/// Gives a new player a sword and extra health.
fn equip_player(
    mut players: Query<(&mut Equipment, &mut Health, &mut BaseMaxHealth), Added<Player>>,
) {
    for (mut equipment, mut health, mut base) in &mut players {
        equipment.weapon = Some(ItemInstance::new(SWORD_ITEM));
        // The player module keeps `Health::max` in sync with `BaseMaxHealth` (and Toughness).
        base.0 = PLAYER_HEALTH;
        *health = Health::new(PLAYER_HEALTH);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut slot: ResMut<DemoSlot>,
    mut run: Option<ResMut<RunState>>,
    mut players: Query<(Entity, &mut Health), (With<Player>, Without<Monster>)>,
    wardens: Query<(Entity, &Monster, &Health), Without<Player>>,
    mut floors: MessageWriter<FloorGenerated>,
    mut damage: MessageWriter<DamageRequested>,
    mut log: ResMut<EventLog>,
) {
    if keyboard.just_pressed(KeyCode::KeyS) {
        slot.0 = 1 - slot.0;
        log.push(format!("boss slot {} — restarting", slot.0));
        restart(slot.0, run.as_deref_mut(), &mut floors);
    }
    if keyboard.just_pressed(KeyCode::KeyR) {
        log.push("restarting".into());
        restart(slot.0, run.as_deref_mut(), &mut floors);
    }
    if keyboard.just_pressed(KeyCode::KeyH) {
        for (_, mut health) in &mut players {
            health.current = health.max;
        }
    }
    if keyboard.just_pressed(KeyCode::KeyK) {
        let player = players.iter().next().map(|(e, _)| e);
        for (warden, monster, health) in &wardens {
            if monster.0 == STONE_WARDEN {
                // Through combat, as if the player hit it (Ability: armor doesn't matter here).
                damage.write(DamageRequested {
                    source: player,
                    target: warden,
                    amount: health.max * 0.25,
                    kind: DamageKind::Ability,
                    trains: None,
                });
            }
        }
    }
}

/// Logs deaths, loot and boss phases.
#[allow(clippy::type_complexity)]
fn log_events(
    mut died: MessageReader<EntityDied>,
    mut items: MessageReader<ItemGained>,
    mut gold: MessageReader<GoldGained>,
    phases: Query<(&Name, &BossPhase), Changed<BossPhase>>,
    names: Query<&Name>,
    mut log: ResMut<EventLog>,
) {
    for death in died.read() {
        let name = names
            .get(death.entity)
            .map_or("something".into(), |n| n.to_string());
        log.push(format!("{name} died"));
    }
    for item in items.read() {
        log.push(format!("loot: {} × {}", item.amount, item.item));
    }
    for gold in gold.read() {
        log.push(format!("loot: {} gold", gold.amount));
    }
    for (name, phase) in &phases {
        if phase.current > 1 {
            log.push(format!(
                "{name}: phase {} of {}",
                phase.current, phase.total
            ));
        }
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

#[allow(clippy::type_complexity)]
fn update_hud(
    slot: Res<DemoSlot>,
    log: Res<EventLog>,
    players: Query<&Health, With<Player>>,
    bosses: Query<(&Name, &Health, &BossSlot, &BossPhase)>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string(), String::new()];
    lines.push(format!(
        "Boss slot: {} ({})",
        slot.0,
        if slot.0 == 0 { "basic" } else { "advanced" }
    ));
    if let Ok(health) = players.single() {
        lines.push(format!("Player HP {:.0}/{:.0}", health.current, health.max));
    }
    for (name, health, boss_slot, phase) in &bosses {
        lines.push(format!(
            "{name}: HP {:.0}/{:.0}   slot {}   phase {}/{}",
            health.current, health.max, boss_slot.0, phase.current, phase.total
        ));
    }
    lines.push(String::new());
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

fn draw_health_bars(
    mut gizmos: Gizmos,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    bars: Query<(&Transform, &Health, Has<Dead>, Has<BossPhase>)>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let (right, up) = (camera.right().as_vec3(), camera.up().as_vec3());
    for (transform, health, dead, boss) in &bars {
        let fraction = (health.current / health.max.max(1.0)).clamp(0.0, 1.0);
        let (width, lift) = if boss { (2.4, 3.4) } else { (1.2, 2.2) };
        let left = transform.translation + Vec3::Y * lift - right * width / 2.0;
        let end = left + right * width;
        let fill = if dead {
            Color::srgb(0.5, 0.5, 0.5)
        } else {
            Color::srgb(1.0, 0.2, 0.2)
        };
        let middle = left.lerp(end, fraction);
        for i in 0..4 {
            let offset = up * (i as f32 * 0.025);
            gizmos.line(left + offset, middle + offset, fill);
            gizmos.line(middle + offset, end + offset, Color::srgb(0.1, 0.1, 0.1));
        }
    }
}

/// The player died (the run is over): start again after a moment.
fn restart_after_death(
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut waited: Local<f32>,
    time: Res<Time>,
) {
    if *state.get() != AppState::RunOver {
        *waited = 0.0;
        return;
    }
    *waited += time.delta_secs();
    if *waited > 2.0 {
        next.set(AppState::InRun);
    }
}

/// `SCREENSHOT=out.png`: walk into the arena in slot 1, knock the Warden into its last phase,
/// take a screenshot during the fight and quit.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    mut step: Local<usize>,
    mut slot: ResMut<DemoSlot>,
    mut run: Option<ResMut<RunState>>,
    grid: Option<Res<FloorGrid>>,
    players: Query<Entity, With<Player>>,
    wardens: Query<(Entity, &Monster, &Health)>,
    mut floors: MessageWriter<FloorGenerated>,
    mut moves: MessageWriter<MoveToIntent>,
    mut damage: MessageWriter<DamageRequested>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 5] = [1.0, 2.0, 9.0, 14.0, 15.0];
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    *step += 1;
    let player = players.iter().next();
    match *step {
        1 => {
            slot.0 = 1;
            restart(1, run.as_deref_mut(), &mut floors);
        }
        2 => {
            // Into the arena, onto the west terrace's foot.
            if let (Some(player), Some(grid)) = (player, grid) {
                let id = FloorGrid::lattice_id(COLUMNS, ARENA_X + 6, MEADOW_ROWS + 7);
                moves.write(MoveToIntent {
                    entity: player,
                    destination: grid.world_pos(PointId(id.0)),
                });
            }
        }
        3 => {
            for (warden, monster, health) in &wardens {
                if monster.0 == STONE_WARDEN {
                    damage.write(DamageRequested {
                        source: player,
                        target: warden,
                        amount: health.max * 0.75,
                        kind: DamageKind::Ability,
                        trains: None,
                    });
                }
            }
        }
        4 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        5 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
