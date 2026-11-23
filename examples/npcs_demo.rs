//! NPCs demo: a floor-0 mock with the greeter, the camp (cauldron, rune desk), a few critters,
//! the stairs, and the four city NPCs (merchant, healer, rune teacher, tavern keeper) standing
//! in a row on the east side.
//!
//! `cargo run --example npcs_demo`
//!
//! Everything is the real game code: the floor goes through `FloorGenerated`, so the NPCs module
//! spawns its NPCs from the floor's spawn points, the player module walks and clicks, the
//! inventory fills your bag, and so on. The demo only builds the floor by hand and adds a log.
//!
//! Try:
//! - Click the **greeter** (gold gem, next to you). "Just give me a kit": pick a weapon and get
//!   the Tower Key, then click the stairs (north) to see them open. Or "Teach me": the
//!   checklist appears on the left. Pick up the herbs by the cauldron, brew Rune Ink there,
//!   read the rune (I opens your bag), inscribe it at the rune desk, hunt a rat, then talk to
//!   the greeter again.
//! - The **healer** (red gem): `H` hurts you first, `G` gives gold.
//! - The **rune teacher** (purple gem): `R` gives an unread rune, `C` curses your weapon's
//!   first slot (equip a weapon first).
//! - The **tavern keeper** (orange gem): rumours about this seed's bosses. "Food and drink"
//!   asks the merchants module to open its shop (logged here).
//! - The **merchant** (green gem): "Show me your wares" sends the same request.
//! - `D`: pretend you're in the floor-5 city (prices and rumours change with depth).
//! - `Esc` closes the dialogue box; `I` opens your bag.
//!
//! `SCREENSHOT=out.png cargo run --example npcs_demo` talks to the greeter by itself, saves a
//! screenshot of the dialogue box and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::animation::AnimationPlugin;
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::chests::ChestsPlugin;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::abilities::CURSE_OF_FRAILTY;
use project_x::content::biomes::STAIRS_DOWN;
use project_x::content::monsters::RUIN_RAT;
use project_x::core::CorePlugin;
use project_x::core::abilities::Inscription;
use project_x::core::components::{FloorPos, Health, Interactable, Model, Player};
use project_x::core::grid::{
    FloorGrid, Spawn, SpawnKind, StationKind, StationQuality, Terrain, npc,
};
use project_x::core::items::{Equipment, ItemDef, ItemKind};
use project_x::core::messages::{FloorGenerated, GoldGained, InteractIntent, ItemGained};
use project_x::core::profiles::{Leaderboard, Profiles, SaveProblems};
use project_x::core::registry::Registry;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::crafting::CraftingPlugin;
use project_x::effects::EffectsPlugin;
use project_x::enemies::EnemiesPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::merchants::MerchantsPlugin;
use project_x::merchants::api::OpenShopRequested;
use project_x::npcs::NpcsPlugin;
use project_x::npcs::api::{DialogueStarted, Healed, KitReceived, Npc};
use project_x::player::PlayerPlugin;
use project_x::progression::ProgressionPlugin;
use project_x::runes::RunesPlugin;
use project_x::runes::api::{CurseRemoved, RuneRead, RunesRefused};
use project_x::terrain::TerrainPlugin;
use project_x::ui::UiPlugin;
use project_x::world_gen::api::Stairs;

const COLUMNS: u32 = 22;
const ROWS: u32 = 14;
/// The stairs' point (north).
const STAIRS: (u32, u32) = (6, 12);

const HELP: &str = "\
Click NPCs to talk (gems: gold greeter, green merchant, red healer, purple rune teacher, orange tavern)
H: take 30 damage   G: +50 gold   R: an unread rune   C: curse weapon slot Q   D: floor 0 / floor-5 city
I: bag   Esc: close the dialogue box";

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
            EffectsPlugin,
            CraftingPlugin,
            RunesPlugin,
            ChestsPlugin,
        ))
        .add_plugins((AnimationPlugin, UiPlugin, NpcsPlugin, MerchantsPlugin))
        // The UI reads profile resources that persistence would normally provide.
        .add_plugins(project_x::persistence::api::register)
        .init_resource::<Profiles>()
        .init_resource::<Leaderboard>()
        .init_resource::<SaveProblems>()
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .init_resource::<EventLog>()
        // `insert_state` runs `OnEnter(InRun)` before `Startup`, where core rolls the run
        // (`RunState`), so the floor is built in `PostStartup`.
        .add_systems(PostStartup, build_floor)
        .add_systems(OnEnter(AppState::InRun), spawn_log)
        .add_systems(Update, (keys, log_events, update_log, scripted_screenshot))
        .run();
}

#[derive(Resource, Default)]
struct EventLog(Vec<String>);

impl EventLog {
    fn push(&mut self, line: String) {
        info!("{line}");
        self.0.push(line);
        if self.0.len() > 8 {
            self.0.remove(0);
        }
    }
}

#[derive(Component)]
struct LogText;

/// A meadow: the player starts in the south with the greeter next to them, the camp in the
/// middle, the stairs in the north, critters in the west and the city NPCs in the east.
///
/// ```text
///  north  . . . . . . > . . . . . . . . . . . . . . .
///         . r . . . . . . . . . . . . . . . . T . . .     T tavern keeper
///         . . . . . . C . . R . . . . . . . . . . . .     C cauldron, R rune desk
///         . . r . . . . . . . . . . . . . . . U . . .     U rune teacher
///         . . . . . . . . . . . . . . . . . . . . . .
///         . r . . . . . . G . . . . . . . . . H . . .     G greeter, H healer
///         . . . . . . . . @ . . . . . . . . . M . . .     @ start, M merchant
///  south
/// ```
fn demo_grid() -> FloorGrid {
    let mut grid = FloorGrid::lattice(0, COLUMNS, ROWS);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 0..ROWS {
        for x in 0..COLUMNS {
            grid.point_mut(id(x, z)).terrain = if (x, z) == STAIRS {
                Terrain::StairsDown
            } else {
                Terrain::Ground
            };
        }
    }
    let station = |kind| SpawnKind::Station {
        kind,
        quality: StationQuality::City,
    };
    for (x, z, kind) in [
        (8, 1, SpawnKind::PlayerStart),
        (8, 3, SpawnKind::Npc(npc::GREETER)),
        (6, 8, station(StationKind::Cauldron)),
        (10, 8, station(StationKind::RuneDesk)),
        (1, 4, SpawnKind::Monster(RUIN_RAT)),
        (2, 9, SpawnKind::Monster(RUIN_RAT)),
        (1, 11, SpawnKind::Monster(RUIN_RAT)),
        (18, 1, SpawnKind::Npc(npc::MERCHANT)),
        (18, 4, SpawnKind::Npc(npc::HEALER)),
        (18, 7, SpawnKind::Npc(npc::RUNE_TEACHER)),
        (18, 10, SpawnKind::Npc(npc::TAVERN_KEEPER)),
    ] {
        grid.spawns.push(Spawn {
            point: id(x, z),
            kind,
        });
    }
    grid.finish();
    grid
}

/// What `world_gen` does when a floor is entered: the grid, the stairs, `FloorGenerated`.
fn build_floor(
    mut commands: Commands,
    run: Option<ResMut<RunState>>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let Some(mut run) = run else {
        return;
    };
    run.depth = 0;
    run.plan.floors[0].kind = FloorKind::Hub;
    let grid = demo_grid();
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
    floors.write(FloorGenerated { depth: 0 });
}

fn spawn_log(mut commands: Commands) {
    commands.spawn((
        Text::new(""),
        TextFont::from_font_size(13.0),
        LogText,
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            right: px(10),
            max_width: px(560),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
}

#[allow(clippy::too_many_arguments)]
fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut players: Query<(Entity, &mut Health, Option<&mut Equipment>), With<Player>>,
    mut run: Option<ResMut<RunState>>,
    items: Res<Registry<ItemDef>>,
    mut gold: MessageWriter<GoldGained>,
    mut gains: MessageWriter<ItemGained>,
    mut log: ResMut<EventLog>,
) {
    for (player, mut health, equipment) in &mut players {
        if keyboard.just_pressed(KeyCode::KeyH) {
            health.current = (health.current - 30.0).max(1.0);
            log.push(format!("ouch: {:.0}/{:.0} HP", health.current, health.max));
        }
        if keyboard.just_pressed(KeyCode::KeyG) {
            gold.write(GoldGained {
                entity: player,
                amount: 50,
            });
            log.push("+50 gold".into());
        }
        if keyboard.just_pressed(KeyCode::KeyR) {
            // The first rune whose ability this run doesn't know yet.
            let known = |def: &ItemDef| match &def.kind {
                ItemKind::Rune(rune) => run
                    .as_ref()
                    .is_some_and(|r| r.known_abilities.contains(&rune.ability)),
                _ => true,
            };
            if let Some(rune) = items.iter().find(|def| !known(def)) {
                gains.write(ItemGained::stack(player, rune.id, 1));
                log.push(format!("got an unread rune ({})", rune.id));
            }
        }
        if keyboard.just_pressed(KeyCode::KeyC) {
            let mut cursed = false;
            if let Some(mut equipment) = equipment
                && let Some(weapon) = equipment.weapon.as_mut()
                && let Some(slot) = weapon.active_inscriptions.first_mut()
            {
                *slot = Inscription::Cursed(CURSE_OF_FRAILTY);
                cursed = true;
            }
            log.push(if cursed {
                "your weapon's first slot is cursed".into()
            } else {
                "no weapon with a rune slot to curse".into()
            });
        }
    }
    if keyboard.just_pressed(KeyCode::KeyD)
        && let Some(run) = run.as_deref_mut()
    {
        run.depth = if run.depth == 0 { 5 } else { 0 };
        log.push(format!(
            "now pretending to be on floor {} (prices, rumours)",
            run.depth
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn log_events(
    mut log: ResMut<EventLog>,
    npcs: Query<&Npc>,
    mut started: MessageReader<DialogueStarted>,
    mut kits: MessageReader<KitReceived>,
    mut healed: MessageReader<Healed>,
    mut shops: MessageReader<OpenShopRequested>,
    mut read: MessageReader<RuneRead>,
    mut removed: MessageReader<CurseRemoved>,
    mut refused: MessageReader<RunesRefused>,
) {
    for s in started.read() {
        let name = npcs.get(s.npc).map_or("?", |n| n.0);
        log.push(format!("talking to the {name}"));
    }
    for k in kits.read() {
        log.push(match k {
            KitReceived::Weapon {
                weapon, tutorial, ..
            } => format!(
                "weapon: {weapon} ({})",
                if *tutorial { "tutorial" } else { "kit" }
            ),
            KitReceived::TowerKey { .. } => "the Tower Key! The stairs open for you.".into(),
        });
    }
    for h in healed.read() {
        log.push(format!("healed {:.0} HP for {} gold", h.amount, h.fee));
    }
    for s in shops.read() {
        log.push(format!(
            "OpenShopRequested({}): the merchants module (task 14) opens the shop",
            s.shop
        ));
    }
    for r in read.read() {
        log.push(format!("rune read: {} (safe: {})", r.ability, r.safe));
    }
    for r in removed.read() {
        log.push(format!("curse removed: {}", r.curse));
    }
    for r in refused.read() {
        log.push(format!("runes refused: {}", r.reason.text()));
    }
}

fn update_log(
    log: Res<EventLog>,
    players: Query<(&Health, Option<&project_x::core::items::Gold>), With<Player>>,
    run: Option<Res<RunState>>,
    mut text: Query<&mut Text, With<LogText>>,
) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    let status = players
        .iter()
        .map(|(h, g)| {
            format!(
                "HP {:.0}/{:.0}   gold {}   floor {}",
                h.current,
                h.max,
                g.map_or(0, |g| g.0),
                run.as_ref().map_or(0, |r| r.depth)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    text.0 = format!("{HELP}\n\n{status}\n\n{}", log.0.join("\n"));
}

/// `SCREENSHOT=path`: talk to the greeter, save a screenshot, quit.
fn scripted_screenshot(
    mut commands: Commands,
    mut frame: Local<u32>,
    players: Query<Entity, With<Player>>,
    npcs: Query<(Entity, &Npc)>,
    mut intents: MessageWriter<InteractIntent>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    match *frame {
        60 => {
            let greeter = npcs.iter().find(|(_, n)| n.0 == npc::GREETER);
            if let (Ok(player), Some((greeter, _))) = (players.single(), greeter) {
                intents.write(InteractIntent {
                    actor: player,
                    target: Some(greeter),
                });
            }
        }
        120 => {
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
