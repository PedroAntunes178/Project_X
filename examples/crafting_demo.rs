//! Crafting demo: a small camp with a cauldron, an abandoned cauldron and a campfire, and a
//! player carrying starter ingredients.
//!
//! `cargo run --example crafting_demo`
//!
//! Everything here is the real game code: the floor goes through `FloorGenerated`, so the
//! crafting module spawns the stations from the floor's spawn points; clicking one opens its
//! window (`ModalWindow`: the game freezes while it's open), and crafting goes through the
//! inventory (ingredients used, output added), progression (Potion Making / Cooking XP, applied
//! once the window closes) and effects (brewed potions become identified; food can be eaten
//! from the quick slots or the inventory window). The UI module adds the HUD, toasts and Esc.
//!
//! Controls:
//! - Click a station to walk there and open it. Brew / Cook in the window; Esc or Close.
//! - `G`: +5 of every ingredient.   `L`: +5 Potion Making and Cooking levels.
//! - `H`: a hostile training dummy appears next to the stations (or goes away): stations then
//!   refuse with "You can't do that with enemies near".
//! - `I`: inventory (eat food, look at brewed potions).
//!
//! West: cauldron (city quality). Middle: campfire. East: abandoned cauldron (field quality:
//! half XP).
//!
//! `SCREENSHOT=out.png cargo run --example crafting_demo` opens the cauldron by itself, brews
//! twice, saves a screenshot and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::animation::AnimationPlugin;
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::VERDANT_RUINS;
use project_x::content::gatherables::{
    FROST_BERRY, GLIMMER_LICHEN, MOSS_HERB, PALE_CAP, RUINSHADE, SUNBERRY,
};
use project_x::content::monsters::MOSS_SLIME;
use project_x::content::skills::{COOKING, POTION_MAKING};
use project_x::core::CorePlugin;
use project_x::core::components::{Faction, Health, Model, Player, Station};
use project_x::core::grid::{FloorGrid, Spawn, SpawnKind, StationKind, StationQuality, Terrain};
use project_x::core::ids::ItemId;
use project_x::core::messages::{FloorGenerated, InteractIntent, ItemGained, SkillXpGained};
use project_x::core::monsters::MonsterDef;
use project_x::core::registry::Registry;
use project_x::core::skills::Skills;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::crafting::CraftingPlugin;
use project_x::crafting::api::{CraftRefused, CraftRequested, Crafted, refusal_text};
use project_x::crafting::recipes::HEALING_POTION_RECIPE;
use project_x::effects::EffectsPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::player::PlayerPlugin;
use project_x::progression::ProgressionPlugin;
use project_x::progression::api::SkillLeveledUp;
use project_x::terrain::TerrainPlugin;
use project_x::ui::UiPlugin;

/// The demo floor pretends to be this deep.
const DEPTH: u32 = 3;
const COLUMNS: u32 = 15;
const ROWS: u32 = 11;

/// Every ingredient of the base game, with how many the player starts with.
const STARTER_KIT: [(ItemId, u32); 6] = [
    (MOSS_HERB, 8),
    (SUNBERRY, 8),
    (RUINSHADE, 4),
    (FROST_BERRY, 4),
    (PALE_CAP, 4),
    (GLIMMER_LICHEN, 2),
];

const HELP: &str = "\
Click a station: open it (Brew / Cook, Esc closes)   I: inventory
G: +5 of every ingredient   L: +5 Potion Making & Cooking   H: hostile dummy on/off";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            AnimationPlugin,
            ProgressionPlugin,
            InventoryPlugin,
            EffectsPlugin,
            CraftingPlugin,
            UiPlugin,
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
                give_starter_kit,
                keys,
                log_events,
                update_hud,
                scripted_screenshot,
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
        if self.0.len() > 8 {
            self.0.remove(0);
        }
    }
}

#[derive(Component)]
struct Hud;

/// The hostile dummy spawned with `H`.
#[derive(Component)]
struct Dummy;

/// A flat camp: the player starts at the south edge, the three stations stand in a row.
fn demo_grid() -> FloorGrid {
    let mut grid = FloorGrid::lattice(DEPTH, COLUMNS, ROWS);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 0..ROWS {
        for x in 0..COLUMNS {
            grid.point_mut(id(x, z)).terrain = Terrain::Ground;
        }
    }
    grid.spawns.push(Spawn {
        point: id(4, 4),
        kind: SpawnKind::PlayerStart,
    });
    let stations = [
        (3, StationKind::Cauldron, StationQuality::City),
        (7, StationKind::Campfire, StationQuality::Field),
        (11, StationKind::Cauldron, StationQuality::Field),
    ];
    for (x, kind, quality) in stations {
        grid.spawns.push(Spawn {
            point: id(x, 6),
            kind: SpawnKind::Station { kind, quality },
        });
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

/// The player gets the starter kit once it exists (the player module spawns it on the floor).
fn give_starter_kit(players: Query<Entity, Added<Player>>, mut gained: MessageWriter<ItemGained>) {
    for player in &players {
        for (item, amount) in STARTER_KIT {
            gained.write(ItemGained::stack(player, item, amount));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn keys(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut players: Query<(Entity, &mut Skills), With<Player>>,
    stations: Query<&Transform, With<Station>>,
    dummies: Query<Entity, With<Dummy>>,
    monsters: Res<Registry<MonsterDef>>,
    mut gained: MessageWriter<ItemGained>,
    mut log: ResMut<EventLog>,
) {
    if keyboard.just_pressed(KeyCode::KeyG) {
        for (player, _) in &players {
            for (item, _) in STARTER_KIT {
                gained.write(ItemGained::stack(player, item, 5));
            }
        }
    }
    if keyboard.just_pressed(KeyCode::KeyL) {
        for (_, mut skills) in &mut players {
            for skill in [POTION_MAKING, COOKING] {
                let progress = skills.get_mut(skill);
                progress.level = (progress.level + 5).min(99);
                log.push(format!("{skill} is now level {}", progress.level));
            }
        }
    }
    if keyboard.just_pressed(KeyCode::KeyH) {
        if dummies.is_empty() {
            // In front of the middle station (the campfire): every station is in range.
            let at = stations
                .iter()
                .map(|t| t.translation)
                .reduce(|a, b| a + b)
                .map_or(Vec3::ZERO, |sum| sum / stations.iter().count() as f32)
                + Vec3::new(0.0, 0.0, 2.0);
            let model = monsters.get(MOSS_SLIME).map(|m| m.model);
            let mut dummy = commands.spawn((
                Name::new("Hostile dummy"),
                Dummy,
                Faction::Hostile,
                Health::new(30.0),
                Transform::from_translation(at),
                DespawnOnExit(AppState::InRun),
            ));
            if let Some(model) = model {
                dummy.insert(Model(model));
            }
            log.push("a hostile dummy appeared near the stations".into());
        } else {
            for dummy in &dummies {
                commands.entity(dummy).despawn();
            }
            log.push("the dummy is gone".into());
        }
    }
}

fn log_events(
    mut crafted: MessageReader<Crafted>,
    mut refused: MessageReader<CraftRefused>,
    mut xp: MessageReader<SkillXpGained>,
    mut level_ups: MessageReader<SkillLeveledUp>,
    mut log: ResMut<EventLog>,
) {
    for c in crafted.read() {
        let how = if c.failed { "FAILED, got" } else { "made" };
        log.push(format!("{}: {how} {} x{}", c.recipe, c.output, c.amount));
    }
    for r in refused.read() {
        log.push(format!("refused: {}", refusal_text(r.reason)));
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
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(8.0),
            left: Val::Px(8.0),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
}

fn update_hud(
    log: Res<EventLog>,
    players: Query<&Skills, With<Player>>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string()];
    if let Ok(skills) = players.single() {
        lines.push(format!(
            "Potion Making {}   Cooking {}",
            skills.level(POTION_MAKING),
            skills.level(COOKING)
        ));
    }
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=out.png`: open the city cauldron (as if clicked from close by), brew two
/// Healing Potions, save a screenshot of the window and quit.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut step: Local<usize>,
    mut players: Query<(Entity, &mut Transform), With<Player>>,
    stations: Query<(Entity, &Station, &Transform), Without<Player>>,
    mut interacts: MessageWriter<InteractIntent>,
    mut requests: MessageWriter<CraftRequested>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 6] = [2.0, 2.5, 3.0, 3.5, 4.5, 5.5];
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    *step += 1;
    let Ok((player, mut player_transform)) = players.single_mut() else {
        return;
    };
    let cauldron = stations
        .iter()
        .find(|(_, s, _)| s.kind == StationKind::Cauldron && s.quality == StationQuality::City);
    let Some((cauldron, _, cauldron_transform)) = cauldron else {
        return;
    };
    match *step {
        1 => {
            // Stand next to it (the demo's shortcut for walking there).
            player_transform.translation = cauldron_transform.translation - Vec3::Z * 1.2;
        }
        2 => {
            interacts.write(InteractIntent {
                actor: player,
                target: Some(cauldron),
            });
        }
        3 | 4 => {
            requests.write(CraftRequested {
                crafter: player,
                station: cauldron,
                recipe: HEALING_POTION_RECIPE,
            });
        }
        5 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        _ => {
            exit.write(AppExit::Success);
        }
    }
}
