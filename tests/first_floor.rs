//! End to end: a new run starts in the hub, the greeter hands over a kit with the Tower Key,
//! and the stairs take the player down to floor 1.
//!
//! Unlike the module tests, this runs the real gameplay plugins together (everything except
//! rendering, sound and UI), so it catches wiring problems between modules: a message nobody
//! registers, a system set ordered the wrong way, a module waiting for something another never
//! sends.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use project_x::chests::ChestsPlugin;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::items::{SWORD_ITEM, TOWER_KEY};
use project_x::core::CorePlugin;
use project_x::core::components::Player;
use project_x::core::grid::{FloorGrid, npc};
use project_x::core::items::Inventory;
use project_x::core::messages::InteractIntent;
use project_x::core::states::{AppState, RunState};
use project_x::crafting::CraftingPlugin;
use project_x::effects::EffectsPlugin;
use project_x::enemies::EnemiesPlugin;
use project_x::foraging::ForagingPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::merchants::MerchantsPlugin;
use project_x::npcs::NpcsPlugin;
use project_x::npcs::api::{DialogueAction, DialogueChoiceIntent, DialogueOption, Next, Npc};
use project_x::player::PlayerPlugin;
use project_x::progression::ProgressionPlugin;
use project_x::runes::RunesPlugin;
use project_x::world_gen::WorldGenPlugin;
use project_x::world_gen::api::Stairs;

/// Every gameplay plugin, headless, one fixed step per update.
fn game() -> App {
    // A fixed seed, so every run of this test builds the same tower (like `SEED=1234 cargo run`).
    // SAFETY: set before any other thread reads the environment; this file has a single test.
    unsafe { std::env::set_var("SEED", "1234") };
    let mut app = App::new();
    // `InputPlugin`: the player module reads the mouse and keyboard (nobody presses anything).
    app.add_plugins((MinimalPlugins, StatesPlugin, bevy::input::InputPlugin))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            PlayerPlugin,
            WorldGenPlugin,
            ForagingPlugin,
            InventoryPlugin,
            ProgressionPlugin,
            CombatPlugin,
            EnemiesPlugin,
            CraftingPlugin,
            EffectsPlugin,
            RunesPlugin,
            ChestsPlugin,
            NpcsPlugin,
            MerchantsPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / project_x::core::GAMEPLAY_HZ,
        )))
        // Click picking ray-casts against meshes; there are none without rendering.
        .init_resource::<Assets<Mesh>>();
    app.update(); // Startup: core rolls the run from `SEED`
    app.insert_state(AppState::InRun);
    for _ in 0..3 {
        app.update(); // build the hub, spawn the player, the NPCs and the stairs
    }
    app
}

fn single<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Entity {
    let mut query = app.world_mut().query_filtered::<Entity, F>();
    let found: Vec<Entity> = query.iter(app.world()).collect();
    assert_eq!(
        found.len(),
        1,
        "expected exactly one {}",
        std::any::type_name::<F>()
    );
    found[0]
}

fn position(app: &App, entity: Entity) -> Vec3 {
    app.world().get::<Transform>(entity).unwrap().translation
}

/// Puts `player` right next to `target` and clicks it.
fn walk_up_and_click(app: &mut App, player: Entity, target: Entity) {
    let at = position(app, target) + Vec3::new(0.5, 0.0, 0.0);
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation = at;
    app.world_mut().write_message(InteractIntent {
        actor: player,
        target: Some(target),
    });
    for _ in 0..5 {
        app.update();
    }
}

fn choose(app: &mut App, player: Entity, action: DialogueAction, next: Next) {
    app.world_mut().write_message(DialogueChoiceIntent {
        player,
        option: DialogueOption { action, next },
    });
    for _ in 0..5 {
        app.update();
    }
}

#[test]
fn the_greeter_kit_opens_the_way_to_floor_one() {
    let mut app = game();
    assert_eq!(
        app.world().resource::<RunState>().depth,
        0,
        "runs start in the hub"
    );
    let player = single::<With<Player>>(&mut app);
    let stairs = single::<With<Stairs>>(&mut app);
    let greeter = {
        let mut npcs = app.world_mut().query::<(Entity, &Npc)>();
        npcs.iter(app.world())
            .find(|(_, npc_)| npc_.0 == npc::GREETER)
            .map(|(entity, _)| entity)
            .expect("the hub has a greeter")
    };

    // Without the Tower Key the stairs stay shut.
    walk_up_and_click(&mut app, player, stairs);
    assert_eq!(
        app.world().resource::<RunState>().depth,
        0,
        "the stairs need the Tower Key"
    );

    // Talk to the greeter and take the sword kit.
    walk_up_and_click(&mut app, player, greeter);
    choose(
        &mut app,
        player,
        DialogueAction::None,
        Next::Node("kit_weapon"),
    );
    choose(
        &mut app,
        player,
        DialogueAction::TakeKit(SWORD_ITEM),
        Next::Node("kit_given"),
    );
    choose(&mut app, player, DialogueAction::None, Next::End);
    let bag = app.world().get::<Inventory>(player).unwrap();
    assert_eq!(bag.count(TOWER_KEY), 1, "the kit includes the Tower Key");
    assert_eq!(app.world().resource::<RunState>().weapon, Some(SWORD_ITEM));

    // Now the stairs take us down.
    walk_up_and_click(&mut app, player, stairs);
    assert_eq!(app.world().resource::<RunState>().depth, 1);
    assert_eq!(app.world().resource::<FloorGrid>().depth, 1);
    assert_eq!(
        single::<With<Player>>(&mut app),
        player,
        "the same player came along"
    );
}
