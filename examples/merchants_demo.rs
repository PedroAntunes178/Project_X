//! Merchants demo: a small square on floor 5 (a city) where you can open the merchant's and
//! the tavern keeper's shops, buy, sell and pay to identify potions.
//!
//! `cargo run --example merchants_demo`
//!
//! Everything here is the real game code. The NPCs module will send `OpenShopRequested` when the
//! player picks "Trade"; until then this demo sends it from the keyboard. The shop window is a
//! `ModalWindow` (the game freezes while it is open); Esc or Close closes it. The inventory
//! module adds bought items, effects records identified potions, the UI module adds the HUD,
//! toasts and Esc.
//!
//! Controls:
//! - `M`: open the merchant.   `T`: open the tavern.
//! - `G`: +100 gold.   `P`: +2 of every potion (all unknown until identified).
//! - `N`: next city (+10 floors: new stock, higher prices and tiers).   `I`: inventory.
//!
//! `SEED=123 cargo run --example merchants_demo` shows the same stock every time.
//!
//! `SCREENSHOT=out.png cargo run --example merchants_demo` opens the merchant by itself, buys
//! some Rune Ink, sells a Gold Key, identifies a potion, saves a screenshot and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::animation::AnimationPlugin;
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::VERDANT_RUINS;
use project_x::content::items::{FIRE_POTION, GOLD_KEY, RUNE_INK};
use project_x::core::CorePlugin;
use project_x::core::components::Player;
use project_x::core::grid::{FloorGrid, Spawn, SpawnKind, Terrain, npc};
use project_x::core::items::{Gold, ItemDef, ItemKind};
use project_x::core::messages::{FloorGenerated, ItemGained};
use project_x::core::registry::Registry;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::FloorKind;
use project_x::effects::EffectsPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::merchants::MerchantsPlugin;
use project_x::merchants::api::{
    BuyIntent, IdentifyIntent, OpenShopRequested, SellIntent, Shopping, Trade, TradeRefused, Traded,
};
use project_x::player::PlayerPlugin;
use project_x::terrain::TerrainPlugin;
use project_x::ui::UiPlugin;

/// The demo starts in the first city.
const DEPTH: u32 = 5;
const COLUMNS: u32 = 11;
const ROWS: u32 = 9;

const HELP: &str = "\
M: merchant   T: tavern   (Esc closes the shop)   I: inventory
G: +100 gold   P: +2 of every potion   N: next city (+10 floors)";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            AnimationPlugin,
            InventoryPlugin,
            EffectsPlugin,
            MerchantsPlugin,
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

/// A flat square; the player starts in the middle.
fn demo_grid(depth: u32) -> FloorGrid {
    let mut grid = FloorGrid::lattice(depth, COLUMNS, ROWS);
    for z in 0..ROWS {
        for x in 0..COLUMNS {
            grid.point_mut(FloorGrid::lattice_id(COLUMNS, x, z)).terrain = Terrain::Ground;
        }
    }
    grid.spawns.push(Spawn {
        point: FloorGrid::lattice_id(COLUMNS, COLUMNS / 2, ROWS / 2),
        kind: SpawnKind::PlayerStart,
    });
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
    if let Some(floor) = run.plan.floors.get_mut(DEPTH as usize) {
        floor.kind = FloorKind::City;
        floor.biome = Some(VERDANT_RUINS);
    }
    commands.insert_resource(demo_grid(DEPTH));
    floors.write(FloorGenerated { depth: DEPTH });
}

/// Some gold and things to sell once the player exists (the player module spawns it).
fn give_starter_kit(
    mut players: Query<(Entity, &mut Gold), Added<Player>>,
    mut gained: MessageWriter<ItemGained>,
) {
    for (player, mut gold) in &mut players {
        gold.0 += 150;
        gained.write(ItemGained::stack(player, GOLD_KEY, 2));
        gained.write(ItemGained::stack(player, FIRE_POTION, 1));
    }
}

fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut players: Query<(Entity, &mut Gold, Has<Shopping>), With<Player>>,
    items: Res<Registry<ItemDef>>,
    mut run: ResMut<RunState>,
    mut open: MessageWriter<OpenShopRequested>,
    mut gained: MessageWriter<ItemGained>,
    mut log: ResMut<EventLog>,
) {
    for (player, mut gold, shopping) in &mut players {
        // Shop hotkeys only while no shop is open (the window has its own buttons).
        if !shopping {
            if keyboard.just_pressed(KeyCode::KeyM) {
                open.write(OpenShopRequested {
                    customer: player,
                    shop: npc::MERCHANT,
                });
            }
            if keyboard.just_pressed(KeyCode::KeyT) {
                open.write(OpenShopRequested {
                    customer: player,
                    shop: npc::TAVERN_KEEPER,
                });
            }
            if keyboard.just_pressed(KeyCode::KeyN) {
                // Not a real descent (no new floor): enough to see another city's shops.
                run.depth += 10;
                log.push(format!("now on floor {} (open a shop again)", run.depth));
            }
        }
        if keyboard.just_pressed(KeyCode::KeyG) {
            gold.0 += 100;
            log.push("+100 gold".into());
        }
        if keyboard.just_pressed(KeyCode::KeyP) {
            for def in items.iter() {
                if matches!(def.kind, ItemKind::Potion(_)) {
                    gained.write(ItemGained::stack(player, def.id, 2));
                }
            }
            log.push("+2 of every potion".into());
        }
    }
}

fn log_events(
    mut traded: MessageReader<Traded>,
    mut refused: MessageReader<TradeRefused>,
    mut log: ResMut<EventLog>,
) {
    for t in traded.read() {
        let what = match t.trade {
            Trade::Bought => "bought",
            Trade::Sold => "sold",
            Trade::Identified => "identified",
        };
        log.push(format!(
            "{} {what} {} x{} for {} gold",
            t.shop, t.item, t.amount, t.gold
        ));
    }
    for r in refused.read() {
        log.push(format!("refused: {}", r.reason.text()));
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
    run: Res<RunState>,
    players: Query<&Gold, With<Player>>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string()];
    if let Ok(gold) = players.single() {
        lines.push(format!("Floor {}   Gold {}", run.depth, gold.0));
    }
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=out.png`: open the merchant, buy two Rune Ink, sell a Gold Key, identify the
/// Fire Potion, save a screenshot and quit.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut step: Local<usize>,
    players: Query<Entity, With<Player>>,
    mut open: MessageWriter<OpenShopRequested>,
    mut buy: MessageWriter<BuyIntent>,
    mut sell: MessageWriter<SellIntent>,
    mut identify: MessageWriter<IdentifyIntent>,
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
    let Ok(player) = players.single() else {
        return;
    };
    match *step {
        1 => {
            open.write(OpenShopRequested {
                customer: player,
                shop: npc::MERCHANT,
            });
        }
        2 => {
            buy.write(BuyIntent {
                customer: player,
                item: RUNE_INK,
                amount: 2,
            });
        }
        3 => {
            sell.write(SellIntent {
                customer: player,
                slot: 0,
                item: GOLD_KEY,
                amount: 1,
            });
        }
        4 => {
            identify.write(IdentifyIntent {
                customer: player,
                potion: FIRE_POTION,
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
