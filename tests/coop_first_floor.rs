//! End to end, local co-op (task 33): the two-player version of `first_floor.rs`. Two players
//! (one on the keyboard, one on a controller) start in the hub with their own characters, both
//! take a kit from the greeter, and the stairs take *both* down to floor 1 and then floor 2.
//! On floor 1 Player 2 falls: the run goes on, and Player 2 gets back up on floor 2. On floor 2
//! Player 1 falls, stays put when asked to walk, and Player 2 takes the stairs alone.
//!
//! Like `first_floor.rs`, this runs the real gameplay plugins together (everything except
//! rendering, sound and UI).

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use project_x::chests::ChestsPlugin;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::characters::{ORC_RAIDER, WANDERER};
use project_x::content::items::{SWORD_ITEM, TOWER_KEY};
use project_x::core::CorePlugin;
use project_x::core::components::{Dead, Health, Player};
use project_x::core::difficulty::revived_health;
use project_x::core::grid::{FloorGrid, npc};
use project_x::core::items::Inventory;
use project_x::core::messages::InteractIntent;
use project_x::core::party::{
    ControlledBy, Party, PartyMember, PlayerDevice, PlayerSlot, PlaysCharacter,
};
use project_x::core::states::{AppState, GameMode, RunState};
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

/// Every gameplay plugin, headless, one fixed step per update, with a party of two.
fn game() -> App {
    // A fixed seed, so every run of this test builds the same tower (like `SEED=1234 cargo run`).
    // SAFETY: set before any other thread reads the environment; this file has a single test.
    unsafe { std::env::set_var("SEED", "1234") };
    let mut app = App::new();
    // `InputPlugin`: the player module reads the mouse and keyboard (nobody presses anything).
    // `TransformPlugin`: the controller's interact button looks for things by world position.
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        bevy::input::InputPlugin,
        bevy::transform::TransformPlugin,
    ))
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
    // What character select does when a controller joins: two seats, two devices.
    let pad = app.world_mut().spawn_empty().id(); // stands in for a connected controller
    app.insert_resource(Party {
        members: vec![
            PartyMember {
                character: WANDERER,
                device: PlayerDevice::KeyboardMouse,
            },
            PartyMember {
                character: ORC_RAIDER,
                device: PlayerDevice::Gamepad(pad),
            },
        ],
    });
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

/// The players, Player 1 first.
fn players(app: &mut App) -> Vec<Entity> {
    let mut query = app
        .world_mut()
        .query_filtered::<(Entity, &PlayerSlot), With<Player>>();
    let mut found: Vec<(PlayerSlot, Entity)> = query
        .iter(app.world())
        .map(|(entity, slot)| (*slot, entity))
        .collect();
    found.sort();
    found.into_iter().map(|(_, entity)| entity).collect()
}

/// `player` talks to the greeter and takes the sword kit.
fn take_kit(app: &mut App, player: Entity, greeter: Entity) {
    walk_up_and_click(app, player, greeter);
    choose(app, player, DialogueAction::None, Next::Node("kit_weapon"));
    choose(
        app,
        player,
        DialogueAction::TakeKit(SWORD_ITEM),
        Next::Node("kit_given"),
    );
    choose(app, player, DialogueAction::None, Next::End);
}

/// Runs updates until the run reaches `depth` (or gives up).
fn wait_for_depth(app: &mut App, depth: u32) {
    for _ in 0..60 {
        if app.world().resource::<RunState>().depth == depth
            && app.world().resource::<FloorGrid>().depth == depth
        {
            // One more frame: the player module places the players (and gets the downed ones
            // back up) when it reads `FloorGenerated`, which may be in the frame after the floor
            // was built (the two systems aren't ordered against each other).
            app.update();
            break;
        }
        app.update();
    }
}

#[test]
fn two_players_go_down_together() {
    let mut app = game();
    assert_eq!(*app.world().resource::<GameMode>(), GameMode::Coop);
    let players = players(&mut app);
    assert_eq!(players.len(), 2, "one character per party member");
    let (first, second) = (players[0], players[1]);
    let world = app.world();
    assert_eq!(
        world.get::<PlaysCharacter>(first),
        Some(&PlaysCharacter(WANDERER))
    );
    assert_eq!(
        world.get::<PlaysCharacter>(second),
        Some(&PlaysCharacter(ORC_RAIDER))
    );
    assert_eq!(
        world.get::<ControlledBy>(first).map(|c| c.0),
        Some(PlayerDevice::KeyboardMouse)
    );
    assert!(matches!(
        world.get::<ControlledBy>(second).map(|c| c.0),
        Some(PlayerDevice::Gamepad(_))
    ));
    assert_ne!(
        position(&app, first),
        position(&app, second),
        "they don't start inside each other"
    );

    let stairs = single::<With<Stairs>>(&mut app);
    let greeter = {
        let mut npcs = app.world_mut().query::<(Entity, &Npc)>();
        npcs.iter(app.world())
            .find(|(_, npc_)| npc_.0 == npc::GREETER)
            .map(|(entity, _)| entity)
            .expect("the hub has a greeter")
    };

    // Each player gets their own kit (loot goes to whoever takes it).
    take_kit(&mut app, first, greeter);
    take_kit(&mut app, second, greeter);
    for player in [first, second] {
        let bag = app.world().get::<Inventory>(player).unwrap();
        assert_eq!(
            bag.count(TOWER_KEY),
            1,
            "every player has their own Tower Key"
        );
    }

    // Player 2 opens the stairs: everyone goes down.
    walk_up_and_click(&mut app, second, stairs);
    wait_for_depth(&mut app, 1);
    assert_eq!(app.world().resource::<RunState>().depth, 1);
    assert_eq!(app.world().resource::<FloorGrid>().depth, 1);
    assert_eq!(
        self::players(&mut app),
        vec![first, second],
        "both came along"
    );
    for player in [first, second] {
        assert!(
            app.world()
                .get::<Health>(player)
                .is_some_and(|h| !h.is_dead())
        );
    }

    // Player 2 falls on floor 1. With Player 1 still standing, the run goes on.
    app.world_mut().get_mut::<Health>(second).unwrap().current = 0.0;
    for _ in 0..3 {
        app.update();
    }
    assert!(
        app.world().get::<Dead>(second).is_some(),
        "Player 2 is down"
    );
    assert!(app.world().get::<Dead>(first).is_none());
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::InRun,
        "one player down is not the end of a co-op run"
    );

    // And on to floor 2: stairs down from floor 1 are open (no key needed past the hub).
    let stairs = {
        let mut query = app.world_mut().query_filtered::<Entity, With<Stairs>>();
        query
            .iter(app.world())
            .next()
            .expect("floor 1 has stairs down")
    };
    walk_up_and_click(&mut app, first, stairs);
    wait_for_depth(&mut app, 2);
    assert_eq!(app.world().resource::<RunState>().depth, 2);
    assert_eq!(self::players(&mut app), vec![first, second]);
    let grid = app.world().resource::<FloorGrid>();
    for player in [first, second] {
        let at = app.world().get::<Transform>(player).unwrap().translation;
        assert!(
            grid.nearest_point(at).is_some_and(|p| grid.is_walkable(p)),
            "both players stand on floor 2"
        );
    }
    // Player 2 got back up at the stairs.
    assert!(
        app.world().get::<Dead>(second).is_none(),
        "Player 2 is back"
    );
    let health = app.world().get::<Health>(second).unwrap();
    assert_eq!(health.current, revived_health(health.max));

    // Now the other way round: Player 1 falls on floor 2, and Player 2 takes the stairs alone.
    app.world_mut().get_mut::<Health>(first).unwrap().current = 0.0;
    for _ in 0..3 {
        app.update();
    }
    assert!(app.world().get::<Dead>(first).is_some(), "Player 1 is down");
    let body = position(&app, first);
    // A click (or anything else) asking the downed player to walk does nothing.
    app.world_mut()
        .write_message(project_x::core::messages::MoveToIntent {
            entity: first,
            destination: body + Vec3::new(4.0, 0.0, 0.0),
        });
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(
        position(&app, first),
        body,
        "a downed player stays where they fell"
    );
    let stairs = {
        let mut query = app.world_mut().query_filtered::<Entity, With<Stairs>>();
        query
            .iter(app.world())
            .next()
            .expect("floor 2 has stairs down")
    };
    // Player 2 plays on a controller: stand by the stairs and press the interact button.
    let at = position(&app, stairs) + Vec3::new(0.5, 0.0, 0.0);
    app.world_mut()
        .get_mut::<Transform>(second)
        .unwrap()
        .translation = at;
    app.update();
    app.world_mut()
        .write_message(project_x::player::api::QuickInteractIntent {
            player: second,
            attack_nearest: true,
        });
    wait_for_depth(&mut app, 3);
    assert_eq!(
        app.world().resource::<RunState>().depth,
        3,
        "Player 2 can take the stairs while Player 1 is down"
    );
    assert!(app.world().get::<Dead>(first).is_none(), "Player 1 is back");
}
