//! App-level tests: real `core` + content + `UiPlugin`, no window or renderer. Input is faked
//! by pressing keys in `ButtonInput<KeyCode>`, and clicks by triggering the button widget's
//! `Activate` event (what a real click does).

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::ui_widgets::Activate;

use super::UiPlugin;
use super::inventory::{InventoryContent, InventoryWindow, ToggleInventory};
use super::menu::LastRunResult;
use super::pause::PauseMenu;
use super::settings::{KeyAction, Rebinding};
use super::toasts::Toast;
use super::widgets::{ButtonActivated, UiAction, UiButton};
use crate::content::BaseContentPlugin;
use crate::content::characters::WANDERER;
use crate::content::items::HEALING_POTION;
use crate::content::skills::SWORD;
use crate::core::CorePlugin;
use crate::core::components::{Dead, Health, ModalWindow, Player};
use crate::core::items::{Equipment, Inventory, InventorySlot};
use crate::core::messages::RunEnded;
use crate::core::party::{ControlledBy, Party, PartyMember, PlayerDevice, PlayerSlot, WindowOwner};
use crate::core::settings::Settings;
use crate::core::states::{AppState, PauseState, RunState};
use crate::inventory::api::{DropIntent, EquipIntent};
use crate::persistence::api::SelectProfileRequested;
use crate::progression::api::SkillLeveledUp;

fn app_in(state: AppState) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        // No `InputPlugin`: tests press keys directly (see `press`).
        .init_resource::<ButtonInput<KeyCode>>()
        .add_plugins((CorePlugin, BaseContentPlugin, UiPlugin))
        .insert_state(state);
    app.update();
    app
}

/// Holds `key` down for one frame, then releases it.
fn press(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

fn spawn_player(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            Player,
            Health::new(100.0),
            Inventory {
                slots: vec![InventorySlot::Stack {
                    item: HEALING_POTION,
                    amount: 2,
                }],
            },
            Equipment::default(),
        ))
        .id()
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn pause_state(app: &App) -> PauseState {
    *app.world().resource::<State<PauseState>>().get()
}

fn count<C: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<(), With<C>>()
        .iter(app.world())
        .count()
}

fn activate(app: &mut App, action: UiAction) {
    app.world_mut().write_message(ButtonActivated {
        button: Entity::PLACEHOLDER,
        action,
    });
    app.update();
}

#[test]
fn esc_pauses_and_resumes() {
    let mut app = app_in(AppState::InRun);
    press(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert_eq!(pause_state(&app), PauseState::Paused);
    assert_eq!(count::<PauseMenu>(&mut app), 1);

    press(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert_eq!(pause_state(&app), PauseState::Running);
    assert_eq!(count::<PauseMenu>(&mut app), 0);
}

#[test]
fn esc_closes_the_top_window_instead_of_pausing() {
    let mut app = app_in(AppState::InRun);
    let older = app.world_mut().spawn(ModalWindow).id();
    app.update();
    let newer = app.world_mut().spawn(ModalWindow).id();
    settle(&mut app);
    assert_eq!(pause_state(&app), PauseState::Frozen);

    press(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert!(
        app.world().get_entity(newer).is_err(),
        "the newest window closes first"
    );
    assert!(app.world().get_entity(older).is_ok());

    press(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert!(app.world().get_entity(older).is_err());
    assert_eq!(
        pause_state(&app),
        PauseState::Running,
        "closing windows never pauses"
    );
}

#[test]
fn inventory_window_opens_freezes_and_closes() {
    let mut app = app_in(AppState::InRun);
    spawn_player(&mut app);
    app.update();

    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 1);
    assert_eq!(pause_state(&app), PauseState::Frozen);
    let content_children = app
        .world_mut()
        .query_filtered::<&Children, With<InventoryContent>>()
        .iter(app.world())
        .map(|children| children.len())
        .sum::<usize>();
    assert!(content_children > 0, "the window is filled in");

    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);
    assert_eq!(pause_state(&app), PauseState::Running);
}

/// A co-op run: Player 1 on the keyboard, Player 2 on a (made-up) controller.
/// Returns the app, the two players and the controller.
fn coop_app() -> (App, Entity, Entity, Entity) {
    let mut app = app_in(AppState::InRun);
    let pad = app.world_mut().spawn_empty().id();
    let first = spawn_player(&mut app);
    let second = spawn_player(&mut app);
    app.world_mut()
        .entity_mut(first)
        .insert((PlayerSlot(0), ControlledBy(PlayerDevice::KeyboardMouse)));
    app.world_mut()
        .entity_mut(second)
        .insert((PlayerSlot(1), ControlledBy(PlayerDevice::Gamepad(pad))));
    let member = |device| PartyMember {
        character: WANDERER,
        device,
    };
    app.insert_resource(Party {
        members: vec![
            member(PlayerDevice::KeyboardMouse),
            member(PlayerDevice::Gamepad(pad)),
        ],
    });
    settle(&mut app);
    (app, first, second, pad)
}

#[test]
fn co_op_inventories_belong_to_their_player_and_freeze_the_game() {
    let (mut app, first, second, _) = coop_app();

    // I opens the keyboard player's inventory; it stops the game for everyone (since task 34).
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    let owners: Vec<Entity> = app
        .world_mut()
        .query_filtered::<&WindowOwner, With<InventoryWindow>>()
        .iter(app.world())
        .map(|owner| owner.0)
        .collect();
    assert_eq!(owners, vec![first]);
    assert_eq!(pause_state(&app), PauseState::Frozen);
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);

    // Player 2's controller opens Player 2's; it closes when Player 2 goes down.
    app.world_mut()
        .write_message(ToggleInventory { player: second });
    settle(&mut app);
    let windows: Vec<Entity> = app
        .world_mut()
        .query::<&InventoryWindow>()
        .iter(app.world())
        .map(|window| window.player)
        .collect();
    assert_eq!(windows, vec![second]);
    app.world_mut().entity_mut(second).insert(Dead);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);
}

#[test]
fn a_controller_players_window_ignores_the_keyboard_and_mouse() {
    let (mut app, first, second, _) = coop_app();
    // Bevy's UI reads the mouse through `PointerInputSettings` (the picking plugin, which these
    // headless tests don't have).
    app.init_resource::<bevy::picking::input::PointerInputSettings>();
    let mouse_on = |app: &App| {
        app.world()
            .resource::<bevy::picking::input::PointerInputSettings>()
            .is_mouse_enabled
    };

    // Player 2's controller opens Player 2's inventory.
    app.world_mut()
        .write_message(ToggleInventory { player: second });
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 1);
    assert!(
        !mouse_on(&app),
        "the mouse doesn't click in Player 2's window"
    );

    // Player 1's Esc and I don't close it (Esc used to close the top window, whoever's it was).
    press(&mut app, KeyCode::Escape);
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 1);
    assert_eq!(pause_state(&app), PauseState::Frozen);

    // Player 2 closes it (their controller's B is a tap of Esc, see `gamepad.rs`).
    app.world_mut()
        .write_message(ToggleInventory { player: second });
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);
    assert!(mouse_on(&app), "the mouse is back");

    // Player 1's own window takes the keyboard: Esc closes it.
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    let owners: Vec<Entity> = app
        .world_mut()
        .query_filtered::<&WindowOwner, With<InventoryWindow>>()
        .iter(app.world())
        .map(|owner| owner.0)
        .collect();
    assert_eq!(owners, vec![first]);
    assert!(mouse_on(&app));
    press(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);
}

/// UI nodes without a parent: screens and windows (and anything orphaned by mistake).
fn root_nodes(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<(), (With<Node>, Without<ChildOf>)>()
        .iter(app.world())
        .count()
}

#[test]
fn closing_the_inventory_while_it_rebuilds_leaves_nothing_behind() {
    let mut app = app_in(AppState::InRun);
    let player = spawn_player(&mut app);
    settle(&mut app);
    let roots_before = root_nodes(&mut app);
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 1);

    // Equipping (or anything else) changes what the window shows: it rebuilds its content at
    // most every 0.25 s. Close it (I) in the very frame that rebuild is due.
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.world_mut()
        .get_mut::<Inventory>(player)
        .unwrap()
        .set_changed();
    press(&mut app, KeyCode::KeyI);
    settle(&mut app);
    assert_eq!(count::<InventoryWindow>(&mut app), 0);
    // The rebuilt content used to be spawned under the window's despawned panel: Bevy warned
    // ("relationship ... relates to an entity that does not exist") and left the nodes behind
    // without a parent.
    assert_eq!(root_nodes(&mut app), roots_before);
}

#[test]
fn the_drop_button_sends_a_drop_intent() {
    let mut app = app_in(AppState::InRun);
    let player = spawn_player(&mut app);
    activate(
        &mut app,
        UiAction::Drop {
            player,
            inventory_slot: 0,
        },
    );
    let sent: Vec<DropIntent> = app
        .world_mut()
        .resource_mut::<Messages<DropIntent>>()
        .drain()
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].entity, sent[0].inventory_slot), (player, 0));
}

#[test]
fn inventory_buttons_send_intents() {
    let mut app = app_in(AppState::InRun);
    let player = spawn_player(&mut app);
    activate(
        &mut app,
        UiAction::Equip {
            player,
            inventory_slot: 0,
        },
    );
    let sent: Vec<EquipIntent> = app
        .world_mut()
        .resource_mut::<Messages<EquipIntent>>()
        .drain()
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].entity, player);
}

#[test]
fn every_player_gets_a_hud() {
    let mut app = app_in(AppState::InRun);
    spawn_player(&mut app);
    spawn_player(&mut app);
    settle(&mut app);
    assert_eq!(count::<super::hud::PlayerHud>(&mut app), 2);
}

#[test]
fn main_menu_to_character_select_to_run() {
    let mut app = app_in(AppState::MainMenu);
    settle(&mut app);

    activate(&mut app, UiAction::SelectProfile(1));
    let selected: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<SelectProfileRequested>>()
        .drain()
        .collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].slot, 1);

    // A real click: the button widget fires `Activate` on the "New Run" button.
    let new_run = app
        .world_mut()
        .query::<(Entity, &UiButton)>()
        .iter(app.world())
        .find(|(_, b)| b.action == UiAction::NewRun)
        .map(|(e, _)| e)
        .expect("the main menu has a New Run button");
    app.world_mut().trigger(Activate { entity: new_run });
    settle(&mut app);
    assert_eq!(app_state(&app), AppState::CharacterSelect);

    activate(&mut app, UiAction::PickCharacter(WANDERER));
    settle(&mut app);
    assert_eq!(app_state(&app), AppState::InRun);
    assert_eq!(app.world().resource::<RunState>().character, WANDERER);
}

#[test]
fn run_over_screen_keeps_the_result() {
    let mut app = app_in(AppState::InRun);
    app.world_mut().write_message(RunEnded {
        victory: false,
        depth: 7,
        elapsed_secs: 90.0,
        cause: Some("Slain by a test".into()),
    });
    settle(&mut app);
    assert_eq!(app_state(&app), AppState::RunOver);
    assert_eq!(app.world().resource::<LastRunResult>().0.depth, 7);

    activate(&mut app, UiAction::ToMainMenu);
    settle(&mut app);
    assert_eq!(app_state(&app), AppState::MainMenu);
}

#[test]
fn level_ups_make_toasts() {
    let mut app = app_in(AppState::InRun);
    let player = spawn_player(&mut app);
    app.world_mut().write_message(SkillLeveledUp {
        entity: player,
        skill: SWORD,
        new_level: 3,
    });
    app.update();
    assert_eq!(count::<Toast>(&mut app), 1);
}

#[test]
fn locks_and_rune_readings_make_toasts() {
    let mut app = app_in(AppState::InRun);
    let player = spawn_player(&mut app);
    app.world_mut()
        .write_message(crate::chests::api::KeyNeeded {
            actor: player,
            target: player,
            key: crate::core::items::KeyKind::Gold,
        });
    app.world_mut()
        .write_message(crate::runes::api::RunesRefused {
            actor: player,
            reason: crate::runes::api::RunesRefusal::AlreadyKnown,
        });
    app.update();
    assert_eq!(count::<Toast>(&mut app), 2);
}

#[test]
fn rebinding_takes_the_next_key() {
    let mut app = app_in(AppState::MainMenu);
    activate(&mut app, UiAction::OpenSettings);
    activate(&mut app, UiAction::Rebind(KeyAction::Map));
    assert_eq!(app.world().resource::<Rebinding>().0, Some(KeyAction::Map));

    press(&mut app, KeyCode::KeyN);
    assert_eq!(app.world().resource::<Settings>().keys.map, KeyCode::KeyN);
    assert_eq!(app.world().resource::<Rebinding>().0, None);
}

/// Task 26: a settings file from before the Interact key (map on Space) gets the map moved to M,
/// and the player is told once, with a toast when the run starts.
#[test]
fn old_settings_with_the_map_on_space_move_it_to_m_once() {
    let mut app = app_in(AppState::MainMenu);
    let old: Settings = ron::from_str("(keys: (map: Space))").unwrap();
    app.world_mut().insert_resource(old);
    app.update();
    let keys = &app.world().resource::<Settings>().keys;
    assert_eq!(keys.map, KeyCode::KeyM);
    assert_eq!(keys.interact, KeyCode::Space);

    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::InRun);
    settle(&mut app);
    assert_eq!(count::<Toast>(&mut app), 1);
    // Only once.
    settle(&mut app);
    assert_eq!(count::<Toast>(&mut app), 1);
}
