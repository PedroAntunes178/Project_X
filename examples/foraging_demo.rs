//! Foraging demo: a flat meadow full of plants from both M1 biomes, and a player to pick them.
//!
//! `cargo run --example foraging_demo`
//!
//! Everything here is the real game code: the floor goes through `FloorGenerated`, so the
//! foraging module spawns the plants from the floor's spawn points, the player module spawns
//! and moves the player, inventory fills the bag and progression trains Foraging. The demo only
//! builds the floor by hand and adds a few keys and a HUD.
//!
//! Controls:
//! - Click a plant to walk there and pick it. Click the ground to walk. Scroll to zoom.
//! - `R`: rebuild the floor with the same `FloorMemory` (as when you come back to a floor):
//!   gathered plants stay gone.
//! - `C`: forget what was gathered and rebuild: every plant is back.
//! - `L`: +5 Foraging levels (each level above 1 gives +5% yield, so you start seeing doubles).
//!
//! West half: Verdant Ruins plants (Moss Herb, Sunberry, Ruinshade). East half: Frost Caverns
//! plants (Frost Berry, Pale Cap, Glimmer Lichen).
//!
//! `SCREENSHOT=out.png cargo run --example foraging_demo` picks two plants by itself, saves a
//! screenshot, rebuilds the floor, logs what's left and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::VERDANT_RUINS;
use project_x::content::gatherables::{
    FROST_BERRY, GLIMMER_LICHEN, MOSS_HERB, PALE_CAP, RUINSHADE, SUNBERRY,
};
use project_x::content::skills::FORAGING;
use project_x::core::CorePlugin;
use project_x::core::components::{Gatherable, Player};
use project_x::core::grid::{FloorGrid, Spawn, SpawnKind, Terrain};
use project_x::core::ids::ItemId;
use project_x::core::items::{Inventory, ItemDef};
use project_x::core::messages::{FloorGenerated, ItemGained, MoveToIntent, SkillXpGained};
use project_x::core::registry::Registry;
use project_x::core::skills::{Skills, xp_to_next_level};
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::foraging::ForagingPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::player::{PendingInteraction, PlayerPlugin, api::PlayerInputSystems};
use project_x::progression::ProgressionPlugin;
use project_x::progression::api::SkillLeveledUp;
use project_x::terrain::TerrainPlugin;

/// The demo floor pretends to be this deep (Foraging XP grows with depth).
const DEPTH: u32 = 3;
const COLUMNS: u32 = 23;
const ROWS: u32 = 15;

/// Every plant of the base game: west half Verdant Ruins, east half Frost Caverns.
const PLANTS: [ItemId; 6] = [
    MOSS_HERB,
    SUNBERRY,
    RUINSHADE,
    FROST_BERRY,
    PALE_CAP,
    GLIMMER_LICHEN,
];

const HELP: &str = "\
Click a plant: pick it   Scroll: zoom
R: rebuild floor (same memory)   C: forget gathered plants + rebuild   L: +5 Foraging levels";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            ProgressionPlugin,
            InventoryPlugin,
            ForagingPlugin,
        ))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .init_resource::<EventLog>()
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

#[derive(Component)]
struct Hud;

/// A flat meadow: the player starts at the south edge, the plants stand in a loose grid,
/// one column pair per plant kind.
fn demo_grid() -> FloorGrid {
    let mut grid = FloorGrid::lattice(DEPTH, COLUMNS, ROWS);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 0..ROWS {
        for x in 0..COLUMNS {
            // Round the corners off a little.
            let corner = (x.min(COLUMNS - 1 - x) + z.min(ROWS - 1 - z)) < 2;
            if !corner {
                grid.point_mut(id(x, z)).terrain = Terrain::Ground;
            }
        }
    }
    grid.spawns.push(Spawn {
        point: id(COLUMNS / 2, 2),
        kind: SpawnKind::PlayerStart,
    });
    for (kind, item) in PLANTS.iter().enumerate() {
        let column = 2 + kind as u32 * 3 + if kind >= 3 { 1 } else { 0 };
        for row in 0..4 {
            // Stagger every other row so the plants don't stand in a perfect grid.
            let x = column + row % 2;
            grid.spawns.push(Spawn {
                point: id(x, 5 + row * 2),
                kind: SpawnKind::Gatherable(*item),
            });
        }
    }
    grid.finish();
    grid
}

/// Builds the floor and announces it, like `world_gen` does in the game.
fn start_floor(
    mut commands: Commands,
    run: Option<ResMut<RunState>>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let Some(mut run) = run else {
        return; // not rolled yet (see `main`)
    };
    run.depth = DEPTH;
    let floor = &mut run.plan.floors[DEPTH as usize];
    floor.kind = FloorKind::Normal;
    floor.biome = Some(VERDANT_RUINS);
    commands.insert_resource(demo_grid());
    floors.write(FloorGenerated { depth: DEPTH });
}

/// Rebuilds the floor (`forget` = clear the floor's memory first, so every plant comes back).
fn rebuild(forget: bool, run: Option<&mut RunState>, floors: &mut MessageWriter<FloorGenerated>) {
    if forget && let Some(memory) = run.and_then(|r| r.memory_mut(DEPTH)) {
        memory.used_spawns.clear();
    }
    floors.write(FloorGenerated { depth: DEPTH });
}

fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut run: Option<ResMut<RunState>>,
    mut players: Query<&mut Skills, With<Player>>,
    mut floors: MessageWriter<FloorGenerated>,
    mut log: ResMut<EventLog>,
) {
    if keyboard.just_pressed(KeyCode::KeyR) {
        log.push("rebuilding the floor (same memory)".into());
        rebuild(false, run.as_deref_mut(), &mut floors);
    }
    if keyboard.just_pressed(KeyCode::KeyC) {
        log.push("forgetting gathered plants, rebuilding".into());
        rebuild(true, run.as_deref_mut(), &mut floors);
    }
    if keyboard.just_pressed(KeyCode::KeyL) {
        for mut skills in &mut players {
            let progress = skills.get_mut(FORAGING);
            progress.level = (progress.level + 5).min(99);
            log.push(format!("Foraging is now level {}", progress.level));
        }
    }
}

fn log_events(
    mut items: MessageReader<ItemGained>,
    mut xp: MessageReader<SkillXpGained>,
    mut level_ups: MessageReader<SkillLeveledUp>,
    defs: Res<Registry<ItemDef>>,
    mut log: ResMut<EventLog>,
) {
    for gained in items.read() {
        let name = defs.get(gained.item).map_or("?", |d| d.name);
        log.push(format!("+{} {name}", gained.amount));
    }
    for gained in xp.read() {
        log.push(format!("+{:.1} {} XP", gained.amount, gained.skill));
    }
    for up in level_ups.read() {
        log.push(format!("{} reached level {}!", up.skill, up.new_level));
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

fn update_hud(
    run: Option<Res<RunState>>,
    log: Res<EventLog>,
    defs: Res<Registry<ItemDef>>,
    players: Query<(&Skills, &Inventory), With<Player>>,
    plants: Query<(), With<Gatherable>>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string(), String::new()];
    let gathered = run
        .as_deref()
        .and_then(|r| r.memory(DEPTH))
        .map_or(0, |m| m.used_spawns.len());
    lines.push(format!(
        "Plants on the floor: {}   gathered (FloorMemory::used_spawns): {gathered}",
        plants.iter().count()
    ));
    if let Ok((skills, inventory)) = players.single() {
        let foraging = skills.get(FORAGING);
        lines.push(format!(
            "Foraging level {}  ({:.0} / {:.0} XP)",
            foraging.level,
            foraging.xp,
            xp_to_next_level(foraging.level)
        ));
        let bag: Vec<String> = PLANTS
            .iter()
            .filter(|item| inventory.count(**item) > 0)
            .map(|item| {
                let name = defs.get(*item).map_or("?", |d| d.name);
                format!("{name} x{}", inventory.count(*item))
            })
            .collect();
        lines.push(format!("Bag: {}", bag.join(", ")));
    }
    lines.push(String::new());
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=out.png`: pick the two plants closest to the start (as if clicked), save a
/// screenshot, rebuild the floor with the same memory, log what's left and quit.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    mut step: Local<usize>,
    mut run: Option<ResMut<RunState>>,
    players: Query<(Entity, &Transform), With<Player>>,
    plants: Query<(Entity, &Transform), With<Gatherable>>,
    mut floors: MessageWriter<FloorGenerated>,
    mut moves: MessageWriter<MoveToIntent>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 6] = [1.0, 3.5, 5.8, 6.5, 7.0, 7.5];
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
        1 | 2 => {
            // "Click" the nearest plant: the same two things the player module does.
            let here = player_transform.translation;
            let nearest = plants.iter().min_by(|a, b| {
                let da = a.1.translation.distance_squared(here);
                let db = b.1.translation.distance_squared(here);
                da.total_cmp(&db)
            });
            if let Some((plant, transform)) = nearest {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: transform.translation,
                });
                commands
                    .entity(player)
                    .insert(PendingInteraction { target: plant });
            }
        }
        3 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        4 => rebuild(false, run.as_deref_mut(), &mut floors),
        5 => {
            let gathered = run
                .as_deref()
                .and_then(|r| r.memory(DEPTH))
                .map_or(0, |m| m.used_spawns.len());
            info!(
                "after rebuilding: {} plants on the floor, {gathered} remembered as gathered",
                plants.iter().count()
            );
        }
        6 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
