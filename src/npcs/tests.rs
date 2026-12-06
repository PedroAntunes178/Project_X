//! Tests for NPCs: the pure rules first (prices, hints, tutorial rune, the trees' data), then
//! conversations in a headless app: both greeter paths, the healer, trading, the rune teacher,
//! the tutorial checklist, spawning and closing the window.

use std::time::Duration;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use super::api::*;
use super::dialogue::{Choices, DialogueView, Line, TREES, tree_for};
use super::rules::{STARTER_GOLD, TUTORIAL_BONUS_GOLD, tutorial_rune};
use super::talk::DialogueState;
use super::*;
use crate::chests::ChestsPlugin;
use crate::chests::api::Loot;
use crate::combat::CombatPlugin;
use crate::content::BaseContentPlugin;
use crate::content::abilities::{ARCANE_BOLT, CURSE_OF_FRAILTY, POWER_STRIKE};
use crate::content::gatherables::MOSS_HERB;
use crate::content::items::{
    HEALING_POTION, RUNE_ARCANE_BOLT, RUNE_POWER_STRIKE, STAFF_ITEM, SWORD_ITEM, TOWER_KEY,
    TRAVELER_GARB,
};
use crate::core::CorePlugin;
use crate::core::abilities::{AbilityDef, AbilityKind, Inscription};
use crate::core::components::{Faction, Health, ModalWindow, Player};
use crate::core::equipment::EquipSlot;
use crate::core::grid::{FloorGrid, Spawn, SpawnKind, StationKind, StationQuality, Terrain, npc};
use crate::core::ids::{ItemId, MonsterId};
use crate::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemInstance};
use crate::core::messages::{EntityDied, FloorGenerated, InteractIntent, ItemGained};
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};
use crate::core::stats::Stats;
use crate::core::tower::{FloorKind, FloorPlan, TowerPlan};
use crate::crafting::CraftingPlugin;
use crate::crafting::api::{Crafted, RecipeId};
use crate::inventory::InventoryPlugin;
use crate::merchants::api::OpenShopRequested;
use crate::runes::RunesPlugin;
use crate::runes::api::{
    CurseRemoved, Inscribed, RuneRead, RuneSlot, curse_removal_fee, safe_reading_fee,
};

// ------------------------------------------------------------------------------ pure rules

#[test]
fn heal_fee_grows_with_health_and_depth() {
    assert_eq!(heal_fee(0.0, 5), 0);
    assert_eq!(heal_fee(-3.0, 5), 0);
    assert_eq!(heal_fee(f32::NAN, 5), 0);
    // Any healing costs at least 1 gold.
    assert_eq!(heal_fee(0.5, 0), 1);
    assert!(heal_fee(80.0, 5) > heal_fee(40.0, 5));
    assert!(heal_fee(40.0, 15) > heal_fee(40.0, 5));
    // 0.25 gold per HP at depth 0: 100 HP for 25 gold.
    assert_eq!(heal_fee(100.0, 0), 25);
}

#[test]
fn heal_quote_heals_what_the_gold_covers() {
    // Plenty of gold: everything that's missing.
    let full = heal_quote(40.0, 100.0, 1000, 5).unwrap();
    assert_eq!(full.amount, 60.0);
    assert_eq!(full.fee, heal_fee(60.0, 5));
    // Not enough: as many whole points as affordable, never more than the gold.
    let partial = heal_quote(40.0, 100.0, 5, 5).unwrap();
    assert!(partial.amount > 0.0 && partial.amount < 60.0);
    assert!(partial.fee <= 5);
    assert!(
        heal_fee(partial.amount + 1.0, 5) > 5,
        "one more point would cost too much"
    );
    // Nothing to heal, or no gold at all.
    assert_eq!(heal_quote(100.0, 100.0, 50, 5), None);
    assert_eq!(heal_quote(40.0, 100.0, 0, 5), None);
}

#[test]
fn rough_floors_round_to_the_pattern() {
    // Bosses sit around floors ending in 0, mini-bosses around floors ending in 7.
    assert_eq!(rough_floor(9, 10), 10);
    assert_eq!(rough_floor(10, 10), 10);
    assert_eq!(rough_floor(11, 10), 10);
    assert_eq!(rough_floor(19, 10), 20);
    assert_eq!(rough_floor(6, 7), 7);
    assert_eq!(rough_floor(8, 7), 7);
    assert_eq!(rough_floor(16, 7), 17);
}

fn floor(depth: u32, kind: FloorKind) -> FloorPlan {
    FloorPlan {
        depth,
        kind,
        biome: None,
        boss: None,
        boss_slot: None,
        mini_boss: None,
        mini_boss_slot: None,
    }
}

#[test]
fn the_tavern_hints_roughly_where_bosses_wait() {
    let mut floors: Vec<FloorPlan> = (0..=20).map(|d| floor(d, FloorKind::Normal)).collect();
    floors[0].kind = FloorKind::Hub;
    floors[9].kind = FloorKind::Boss;
    floors[9].boss = Some(MonsterId("rat_king"));
    floors[8].mini_boss = Some(MonsterId("skeleton"));
    floors[20].kind = FloorKind::Boss;
    floors[20].boss = Some(MonsterId("stone_warden"));
    let plan = TowerPlan {
        total_floors: 20,
        floors,
    };
    let name = |id: MonsterId| match id.0 {
        "rat_king" => "Rat King",
        "skeleton" => "Skeleton",
        _ => "Stone Warden",
    };

    let hint = boss_hint(&plan, 5, name);
    assert!(hint.contains("Rat King"), "{hint}");
    // Floor 9 is rumoured as "around floor 10", not given away exactly.
    assert!(hint.contains("around floor 10"), "{hint}");
    assert!(
        hint.contains("Skeleton") && hint.contains("floor 7"),
        "{hint}"
    );

    // Past the first boss, the final one is named with its exact floor.
    let hint = boss_hint(&plan, 15, name);
    assert!(
        hint.contains("Stone Warden") && hint.contains("floor 20"),
        "{hint}"
    );
    assert!(!hint.contains("Rat King"));

    // Nothing below the last floor.
    assert!(!boss_hint(&plan, 20, name).contains("Stone Warden"));
}

fn content() -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    app
}

#[test]
fn the_tutorial_rune_fits_the_chosen_weapon() {
    let app = content();
    let items = app.world().resource::<Registry<ItemDef>>();
    let abilities = app.world().resource::<Registry<AbilityDef>>();
    let rune = |weapon| tutorial_rune(items.get(weapon).unwrap(), items, abilities);
    assert_eq!(rune(SWORD_ITEM), Some(RUNE_POWER_STRIKE));
    assert_eq!(rune(STAFF_ITEM), Some(RUNE_ARCANE_BOLT));
    // Not a weapon: nothing.
    assert_eq!(
        tutorial_rune(items.get(TOWER_KEY).unwrap(), items, abilities),
        None
    );
}

#[test]
fn every_npc_has_a_tree_and_every_tree_is_consistent() {
    for name in [
        npc::GREETER,
        npc::MERCHANT,
        npc::HEALER,
        npc::RUNE_TEACHER,
        npc::TAVERN_KEEPER,
    ] {
        assert!(tree_for(name).is_some(), "no dialogue tree for {name}");
        assert!(
            npc_bundle(name, Vec3::ZERO, Vec3::Z).is_some(),
            "no look for {name}"
        );
    }
    for tree in TREES {
        assert!(!tree.nodes.is_empty(), "{}: no nodes", tree.npc);
        for (_, entry) in tree.entries {
            assert!(tree.node(entry).is_some(), "{}: entry {entry}", tree.npc);
        }
        for node in tree.nodes {
            assert_eq!(
                tree.nodes.iter().filter(|n| n.id == node.id).count(),
                1,
                "{}: duplicate node {}",
                tree.npc,
                node.id
            );
            if let Line::Say(text) = node.line {
                assert!(text.is_ascii(), "the default font is ASCII only: {text}");
            }
            for choices in node.choices {
                let next = match choices {
                    Choices::One(choice) => choice.option.next,
                    Choices::UnreadRunes { next } | Choices::Curses { next } => *next,
                };
                if let Next::Node(target) = next {
                    assert!(
                        tree.node(target).is_some(),
                        "{}: {} leads to missing node {target}",
                        tree.npc,
                        node.id
                    );
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------ headless app

/// Everything the tests want to see go by.
#[derive(Resource, Default)]
struct Log {
    shops: Vec<OpenShopRequested>,
    started: Vec<DialogueStarted>,
    ended: Vec<DialogueEnded>,
    healed: Vec<Healed>,
    kits: Vec<KitReceived>,
    read: Vec<RuneRead>,
    removed: Vec<CurseRemoved>,
}

#[allow(clippy::too_many_arguments)]
fn collect(
    mut log: ResMut<Log>,
    mut shops: MessageReader<OpenShopRequested>,
    mut started: MessageReader<DialogueStarted>,
    mut ended: MessageReader<DialogueEnded>,
    mut healed: MessageReader<Healed>,
    mut kits: MessageReader<KitReceived>,
    mut read: MessageReader<RuneRead>,
    mut removed: MessageReader<CurseRemoved>,
) {
    log.shops.extend(shops.read().copied());
    log.started.extend(started.read().copied());
    log.ended.extend(ended.read().copied());
    log.healed.extend(healed.read().copied());
    log.kits.extend(kits.read().copied());
    log.read.extend(read.read().copied());
    log.removed.extend(removed.read().copied());
}

/// A headless run (core, content, inventory, combat, crafting, runes, chests and NPCs) on a flat floor
/// with a cauldron spawn, so the tutorial has somewhere to leave its herbs.
fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            InventoryPlugin,
            CombatPlugin,
            CraftingPlugin,
            RunesPlugin,
            ChestsPlugin,
            NpcsPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / crate::core::GAMEPLAY_HZ,
        )))
        .init_resource::<Log>()
        .add_systems(Update, collect.after(NpcsSystems))
        .insert_state(AppState::InRun);
    let mut grid = FloorGrid::lattice(0, 9, 9);
    for point in &mut grid.points {
        point.terrain = Terrain::Ground;
    }
    grid.finish();
    grid.spawns.push(Spawn {
        point: FloorGrid::lattice_id(9, 6, 6),
        kind: SpawnKind::Station {
            kind: StationKind::Cauldron,
            quality: StationQuality::City,
        },
    });
    app.insert_resource(grid);
    app.update();
    app
}

/// A player at the origin with an empty bag, no gear and `gold`.
fn spawn_player(app: &mut App, gold: u32) -> Entity {
    app.world_mut()
        .spawn((
            Player,
            Faction::Player,
            Health::new(100.0),
            Stats::new([10; 5]),
            crate::core::skills::Skills::default(),
            Inventory::default(),
            Equipment::default(),
            Gold(gold),
            Transform::default(),
        ))
        .id()
}

/// An NPC one meter in front of the origin.
fn spawn_npc(app: &mut App, name: &'static str) -> Entity {
    let bundle = npc_bundle(name, Vec3::new(0.0, 0.0, 1.0), -Vec3::Z).unwrap();
    app.world_mut().spawn(bundle).id()
}

/// `player` clicks `npc` (already in reach).
fn talk(app: &mut App, player: Entity, npc: Entity) {
    app.world_mut().write_message(InteractIntent {
        actor: player,
        target: Some(npc),
    });
    app.update();
}

/// What `player`'s dialogue box shows right now.
fn view_of(app: &mut App, player: Entity) -> Option<DialogueView> {
    app.world_mut()
        .run_system_once(move |state: DialogueState, talks: Query<&Conversation>| {
            state.view(player, talks.get(player).ok()?)
        })
        .unwrap()
}

fn node_of(app: &App, player: Entity) -> Option<&'static str> {
    app.world().get::<Conversation>(player).map(|c| c.node)
}

/// Picks the answer labelled `label` (panics if it isn't offered), then lets a few frames run
/// (items arrive through the inventory module).
fn pick(app: &mut App, player: Entity, label: &str) {
    let view = view_of(app, player).expect("the player is talking");
    let option = view.option(label).unwrap_or_else(|| {
        panic!(
            "{label:?} is not offered; the options are {:?}",
            view.options
        )
    });
    app.world_mut()
        .write_message(DialogueChoiceIntent { player, option });
    for _ in 0..3 {
        app.update();
    }
}

fn count(app: &App, player: Entity, item: ItemId) -> u32 {
    app.world().get::<Inventory>(player).unwrap().count(item)
}

fn weapon(app: &App, player: Entity) -> Option<ItemId> {
    app.world()
        .get::<Equipment>(player)
        .unwrap()
        .weapon
        .as_ref()
        .map(|w| w.item)
}

fn gold(app: &App, player: Entity) -> u32 {
    app.world().get::<Gold>(player).unwrap().0
}

fn run(app: &mut App) -> Mut<'_, RunState> {
    app.world_mut().resource_mut::<RunState>()
}

// ------------------------------------------------------------------------------ dialogue flow

#[test]
fn clicking_an_npc_opens_a_conversation_and_goodbye_ends_it() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let merchant = spawn_npc(&mut app, npc::MERCHANT);

    talk(&mut app, player, merchant);
    assert_eq!(node_of(&app, player), Some("hello"));
    let log = app.world().resource::<Log>();
    assert_eq!(log.started.len(), 1);
    assert_eq!(log.started[0].npc, merchant);
    // The dialogue box is open, and it is a modal window.
    app.update();
    let owners: Vec<Entity> = app
        .world_mut()
        .query_filtered::<&crate::core::party::WindowOwner, (With<DialogueWindow>, With<ModalWindow>)>()
        .iter(app.world())
        .map(|owner| owner.0)
        .collect();
    // One window, the talker's: in co-op only their device drives it.
    assert_eq!(owners, vec![player]);

    pick(&mut app, player, "Goodbye.");
    assert_eq!(node_of(&app, player), None);
    assert_eq!(app.world().resource::<Log>().ended.len(), 1);
    let windows = app
        .world_mut()
        .query::<&DialogueWindow>()
        .iter(app.world())
        .count();
    assert_eq!(windows, 0, "the window closes with the conversation");
}

#[test]
fn far_away_npcs_do_not_talk() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let bundle = npc_bundle(npc::HEALER, Vec3::new(12.0, 0.0, 0.0), Vec3::Z).unwrap();
    let healer = app.world_mut().spawn(bundle).id();
    talk(&mut app, player, healer);
    assert_eq!(node_of(&app, player), None);
}

#[test]
fn closing_the_window_ends_the_conversation() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let merchant = spawn_npc(&mut app, npc::MERCHANT);
    talk(&mut app, player, merchant);
    app.update();
    // What the UI module does on Esc: despawn the newest `ModalWindow`.
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<DialogueWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().entity_mut(window).despawn();
    app.update();
    assert_eq!(node_of(&app, player), None);
    assert_eq!(app.world().resource::<Log>().ended.len(), 1);
}

#[test]
fn options_that_are_not_on_offer_do_nothing() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let greeter = spawn_npc(&mut app, npc::GREETER);
    talk(&mut app, player, greeter);
    // A forged (or stale) "give me the key" while on the welcome screen.
    app.world_mut().write_message(DialogueChoiceIntent {
        player,
        option: DialogueOption {
            action: DialogueAction::SkipTutorial,
            next: Next::End,
        },
    });
    app.update();
    app.update();
    assert_eq!(count(&app, player, TOWER_KEY), 0);
    assert_eq!(node_of(&app, player), Some("welcome"));
}

// ------------------------------------------------------------------------------ greeter

#[test]
fn the_preset_kit_gives_a_weapon_starter_items_and_the_tower_key() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let greeter = spawn_npc(&mut app, npc::GREETER);
    assert_eq!(run(&mut app).weapon, None);

    talk(&mut app, player, greeter);
    assert_eq!(node_of(&app, player), Some("welcome"));
    pick(&mut app, player, "Just give me a kit.");
    pick(&mut app, player, "The sword.");

    assert_eq!(node_of(&app, player), Some("kit_given"));
    assert_eq!(
        weapon(&app, player),
        Some(SWORD_ITEM),
        "the sword is equipped"
    );
    assert_eq!(run(&mut app).weapon, Some(SWORD_ITEM));
    assert_eq!(count(&app, player, TOWER_KEY), 1);
    assert_eq!(count(&app, player, HEALING_POTION), 2);
    let garb = app.world().get::<Equipment>(player).unwrap().armor.clone();
    assert_eq!(garb.map(|a| a.item), Some(TRAVELER_GARB));
    assert_eq!(gold(&app, player), STARTER_GOLD);
    let kits = &app.world().resource::<Log>().kits;
    assert!(kits.contains(&KitReceived::TowerKey { player }));

    pick(&mut app, player, "Thank you.");
    assert_eq!(node_of(&app, player), None);

    // Talking again: the greeter knows you have the key.
    talk(&mut app, player, greeter);
    assert_eq!(node_of(&app, player), Some("farewell"));
    let view = view_of(&mut app, player).unwrap();
    assert!(
        view.option("Just give me a kit.").is_none(),
        "only one kit per player"
    );
}

/// Ticks every lesson off the way the other modules would: by sending their messages.
fn do_every_lesson(app: &mut App, player: Entity) {
    let station = app.world_mut().spawn_empty().id();
    let critter = app.world_mut().spawn_empty().id();
    let world = app.world_mut();
    world.write_message(ItemGained::stack(player, MOSS_HERB, 2));
    world.write_message(Crafted {
        crafter: player,
        station,
        recipe: RecipeId("rune_ink"),
        output: crate::content::items::RUNE_INK,
        amount: 2,
        failed: false,
    });
    world.write_message(RuneRead {
        reader: player,
        rune: RUNE_ARCANE_BOLT,
        ability: ARCANE_BOLT,
        mishap: None,
        safe: false,
    });
    world.write_message(Inscribed {
        inscriber: player,
        slot: RuneSlot::new(EquipSlot::Weapon, AbilityKind::Active, 0),
        ability: ARCANE_BOLT,
        result: Some(Inscription::Ability(ARCANE_BOLT)),
        ink_spent: 2,
        blind: None,
    });
    world.write_message(EntityDied {
        entity: critter,
        killer: Some(player),
        position: Vec3::ZERO,
    });
    app.update();
}

#[test]
fn the_tutorial_gives_a_weapon_then_the_tower_key_when_every_lesson_is_done() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let greeter = spawn_npc(&mut app, npc::GREETER);

    talk(&mut app, player, greeter);
    pick(&mut app, player, "Teach me. (Tutorial)");
    pick(&mut app, player, "The staff.");

    // The weapon and its rune come first: the lessons need them.
    assert_eq!(node_of(&app, player), Some("lessons"));
    assert_eq!(weapon(&app, player), Some(STAFF_ITEM));
    assert_eq!(run(&mut app).weapon, Some(STAFF_ITEM));
    assert_eq!(count(&app, player, RUNE_ARCANE_BOLT), 1);
    assert_eq!(
        count(&app, player, TOWER_KEY),
        0,
        "no key before the lessons"
    );
    assert!(app.world().get::<Tutorial>(player).is_some());

    // Herbs for two brews of Rune Ink wait by the cauldron, as loot to pick up.
    let herbs: Vec<Loot> = app
        .world_mut()
        .query_filtered::<&Loot, With<TutorialHerb>>()
        .iter(app.world())
        .cloned()
        .collect();
    assert_eq!(herbs.len(), 2, "{herbs:?}");
    assert!(
        herbs
            .iter()
            .all(|h| matches!(h, Loot::Item { amount: 2, .. }))
    );

    // Not done yet: no reward on offer.
    let view = view_of(&mut app, player).unwrap();
    assert!(view.option("I've done it all.").is_none());
    assert!(view.line.contains("[ ] Brew Rune Ink"), "{}", view.line);
    pick(&mut app, player, "I'm on it.");

    do_every_lesson(&mut app, player);
    let tutorial = app.world().get::<Tutorial>(player).unwrap();
    assert!(tutorial.is_complete(), "{tutorial:?}");

    talk(&mut app, player, greeter);
    assert_eq!(node_of(&app, player), Some("lessons"));
    pick(&mut app, player, "I've done it all.");
    assert_eq!(node_of(&app, player), Some("graduated"));
    assert_eq!(count(&app, player, TOWER_KEY), 1);
    assert_eq!(count(&app, player, HEALING_POTION), 2);
    assert_eq!(gold(&app, player), STARTER_GOLD + TUTORIAL_BONUS_GOLD);
    assert!(app.world().get::<Tutorial>(player).is_none());
    assert_eq!(
        weapon(&app, player),
        Some(STAFF_ITEM),
        "still the same weapon"
    );
}

#[test]
fn lessons_are_ticked_off_by_the_messages_other_modules_send() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    app.world_mut()
        .entity_mut(player)
        .insert(Tutorial::new(SWORD_ITEM));
    // A non-ingredient doesn't count as gathering; someone else's kill doesn't count either.
    let other = app.world_mut().spawn_empty().id();
    app.world_mut()
        .write_message(ItemGained::stack(player, HEALING_POTION, 1));
    app.world_mut().write_message(EntityDied {
        entity: other,
        killer: Some(other),
        position: Vec3::ZERO,
    });
    app.update();
    let tutorial = app.world().get::<Tutorial>(player).unwrap();
    assert!(!tutorial.is_done(Lesson::Gather));
    assert!(!tutorial.is_done(Lesson::Fight));

    app.world_mut()
        .write_message(ItemGained::stack(player, MOSS_HERB, 1));
    app.update();
    let tutorial = app.world().get::<Tutorial>(player).unwrap();
    assert!(tutorial.is_done(Lesson::Gather));
    assert!(!tutorial.is_complete());
}

#[test]
fn skipping_the_tutorial_still_gives_the_key() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let greeter = spawn_npc(&mut app, npc::GREETER);
    talk(&mut app, player, greeter);
    pick(&mut app, player, "Teach me. (Tutorial)");
    pick(&mut app, player, "The sword.");
    pick(&mut app, player, "Skip the rest, just give me the key.");
    assert_eq!(node_of(&app, player), Some("skipped"));
    assert_eq!(weapon(&app, player), Some(SWORD_ITEM));
    assert_eq!(count(&app, player, TOWER_KEY), 1);
    assert_eq!(gold(&app, player), STARTER_GOLD, "no bonus for skipping");
    assert!(app.world().get::<Tutorial>(player).is_none());
}

// ------------------------------------------------------------------------------ healer

fn hurt(app: &mut App, player: Entity, current: f32) {
    app.world_mut().get_mut::<Health>(player).unwrap().current = current;
}

fn health(app: &App, player: Entity) -> f32 {
    app.world().get::<Health>(player).unwrap().current
}

/// The heal option's label, whatever the price.
fn heal_label(app: &mut App, player: Entity) -> Option<String> {
    view_of(app, player)?
        .options
        .into_iter()
        .find(|(_, o)| o.action == DialogueAction::Heal)
        .map(|(label, _)| label)
}

#[test]
fn the_healer_heals_for_gold_and_never_above_max() {
    let mut app = test_app();
    run(&mut app).depth = 5;
    let player = spawn_player(&mut app, 100);
    hurt(&mut app, player, 40.0);
    let healer = spawn_npc(&mut app, npc::HEALER);

    talk(&mut app, player, healer);
    let fee = heal_fee(60.0, 5);
    let label = heal_label(&mut app, player).unwrap();
    assert_eq!(label, format!("Heal 60 HP ({fee} gold)"));
    pick(&mut app, player, &label);

    assert_eq!(health(&app, player), 100.0);
    assert_eq!(gold(&app, player), 100 - fee);
    let healed = &app.world().resource::<Log>().healed;
    assert_eq!(healed.len(), 1);
    assert_eq!(healed[0].fee, fee);
    // Healthy now: no heal on offer, so no gold can be taken by mistake.
    assert_eq!(heal_label(&mut app, player), None);
    let reply = app
        .world()
        .get::<Conversation>(player)
        .unwrap()
        .reply
        .clone();
    assert!(reply.is_some_and(|r| r.good));
}

#[test]
fn a_poor_patient_gets_what_they_can_afford() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 3);
    hurt(&mut app, player, 10.0);
    let healer = spawn_npc(&mut app, npc::HEALER);
    talk(&mut app, player, healer);
    let label = heal_label(&mut app, player).unwrap();
    pick(&mut app, player, &label);
    let quote = heal_quote(10.0, 100.0, 3, 0).unwrap();
    assert_eq!(health(&app, player), 10.0 + quote.amount);
    assert!(health(&app, player) < 100.0);
    assert_eq!(gold(&app, player), 3 - quote.fee);
}

#[test]
fn the_healer_charges_nothing_without_gold() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    hurt(&mut app, player, 50.0);
    let healer = spawn_npc(&mut app, npc::HEALER);
    talk(&mut app, player, healer);
    pick(&mut app, player, "Heal me. (You can't afford it.)");
    assert_eq!(health(&app, player), 50.0);
    assert_eq!(gold(&app, player), 0);
    let reply = app
        .world()
        .get::<Conversation>(player)
        .unwrap()
        .reply
        .clone();
    assert!(reply.is_some_and(|r| !r.good));
    assert!(app.world().resource::<Log>().healed.is_empty());
}

// ------------------------------------------------------------------------------ trade

#[test]
fn trading_asks_the_merchants_module_to_open_the_shop() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let merchant = spawn_npc(&mut app, npc::MERCHANT);
    talk(&mut app, player, merchant);
    pick(&mut app, player, "Show me your wares.");
    let shops = &app.world().resource::<Log>().shops;
    assert_eq!(shops.len(), 1);
    assert_eq!(shops[0].customer, player);
    assert_eq!(shops[0].shop, npc::MERCHANT);
    // The dialogue box closes so the shop window can take its place.
    assert_eq!(node_of(&app, player), None);

    let tavern = spawn_npc(&mut app, npc::TAVERN_KEEPER);
    talk(&mut app, player, tavern);
    pick(&mut app, player, "Food and drink.");
    let shops = &app.world().resource::<Log>().shops;
    assert_eq!(shops.len(), 2);
    assert_eq!(shops[1].shop, npc::TAVERN_KEEPER);
}

#[test]
fn the_tavern_keeper_shares_rumours_about_the_next_boss() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0);
    let tavern = spawn_npc(&mut app, npc::TAVERN_KEEPER);
    talk(&mut app, player, tavern);
    pick(&mut app, player, "Heard any rumours?");
    let line = view_of(&mut app, player).unwrap().line;
    // The real plan of this seed: the first boss floor below the hub.
    let run = app.world().resource::<RunState>();
    let boss_floor = run
        .plan
        .floors
        .iter()
        .find(|f| f.kind == FloorKind::Boss)
        .unwrap();
    let floor_text = if run.plan.is_final_floor(boss_floor.depth) {
        format!("floor {}", boss_floor.depth)
    } else {
        format!("floor {}", rough_floor(boss_floor.depth, 10))
    };
    assert!(line.contains(&floor_text), "{line}");
}

// ------------------------------------------------------------------------------ rune teacher

#[test]
fn the_rune_teacher_reads_runes_safely_for_a_fee() {
    let mut app = test_app();
    run(&mut app).depth = 5;
    let player = spawn_player(&mut app, 200);
    app.world_mut()
        .get_mut::<Inventory>(player)
        .unwrap()
        .slots
        .push(InventorySlot::Stack {
            item: RUNE_POWER_STRIKE,
            amount: 1,
        });
    let teacher = spawn_npc(&mut app, npc::RUNE_TEACHER);
    talk(&mut app, player, teacher);
    pick(&mut app, player, "Read a rune for me.");

    let tier = app
        .world()
        .resource::<Registry<ItemDef>>()
        .get(RUNE_POWER_STRIKE)
        .unwrap()
        .tier;
    let fee = safe_reading_fee(tier, 5);
    let label = format!("Read the Unread Rune (tier {tier}): {fee} gold");
    pick(&mut app, player, &label);

    assert!(run(&mut app).known_abilities.contains(&POWER_STRIKE));
    assert_eq!(gold(&app, player), 200 - fee);
    let log = app.world().resource::<Log>();
    assert_eq!(log.read.len(), 1);
    assert!(log.read[0].safe);
    let reply = app
        .world()
        .get::<Conversation>(player)
        .unwrap()
        .reply
        .clone();
    assert!(reply.is_some_and(|r| r.good && r.text.contains("Power Strike")));
    // Known now: nothing left to read.
    assert!(view_of(&mut app, player).unwrap().option(&label).is_none());
}

#[test]
fn the_rune_teacher_refuses_without_enough_gold() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 1);
    app.world_mut()
        .get_mut::<Inventory>(player)
        .unwrap()
        .slots
        .push(InventorySlot::Stack {
            item: RUNE_POWER_STRIKE,
            amount: 1,
        });
    let teacher = spawn_npc(&mut app, npc::RUNE_TEACHER);
    talk(&mut app, player, teacher);
    pick(&mut app, player, "Read a rune for me.");
    let option = view_of(&mut app, player)
        .unwrap()
        .options
        .into_iter()
        .find(|(_, o)| matches!(o.action, DialogueAction::SafeRead(_)))
        .unwrap();
    pick(&mut app, player, &option.0);
    assert!(!run(&mut app).known_abilities.contains(&POWER_STRIKE));
    assert_eq!(gold(&app, player), 1, "nothing is charged");
    let reply = app
        .world()
        .get::<Conversation>(player)
        .unwrap()
        .reply
        .clone();
    assert!(reply.is_some_and(|r| !r.good), "the refusal is the reply");
}

#[test]
fn the_rune_teacher_lifts_curses() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 500);
    let mut sword = {
        let items = app.world().resource::<Registry<ItemDef>>();
        ItemInstance::from_def(items.get(SWORD_ITEM).unwrap())
    };
    sword.active_inscriptions[0] = Inscription::Cursed(CURSE_OF_FRAILTY);
    app.world_mut().get_mut::<Equipment>(player).unwrap().weapon = Some(sword);
    let teacher = spawn_npc(&mut app, npc::RUNE_TEACHER);

    talk(&mut app, player, teacher);
    pick(&mut app, player, "Lift a curse.");
    let tier = app
        .world()
        .resource::<Registry<AbilityDef>>()
        .get(CURSE_OF_FRAILTY)
        .unwrap()
        .tier;
    let fee = curse_removal_fee(tier, 0);
    let view = view_of(&mut app, player).unwrap();
    let (label, _) = view
        .options
        .iter()
        .find(|(_, o)| matches!(o.action, DialogueAction::RemoveCurse { .. }))
        .unwrap()
        .clone();
    assert!(label.contains(&format!("{fee} gold")), "{label}");
    pick(&mut app, player, &label);

    let weapon = app.world().get::<Equipment>(player).unwrap().weapon.clone();
    assert_eq!(weapon.unwrap().active_inscriptions[0], Inscription::Empty);
    assert_eq!(gold(&app, player), 500 - fee);
    assert_eq!(app.world().resource::<Log>().removed.len(), 1);
}

// ------------------------------------------------------------------------------ spawning

#[test]
fn npcs_spawn_from_the_floor_and_go_with_it() {
    let mut app = test_app();
    let point = FloorGrid::lattice_id(9, 2, 2);
    app.world_mut()
        .resource_mut::<FloorGrid>()
        .spawns
        .push(Spawn {
            point,
            kind: SpawnKind::Npc(npc::GREETER),
        });
    app.world_mut().write_message(FloorGenerated { depth: 0 });
    app.update();

    let npcs: Vec<(Npc, Faction, String)> = app
        .world_mut()
        .query::<(&Npc, &Faction, &Name)>()
        .iter(app.world())
        .map(|(n, f, name)| (*n, *f, name.to_string()))
        .collect();
    assert_eq!(
        npcs,
        vec![(Npc(npc::GREETER), Faction::Neutral, "Greeter".to_string())]
    );

    // A new floor without NPCs: the greeter is gone.
    app.world_mut().resource_mut::<FloorGrid>().spawns.clear();
    app.world_mut().write_message(FloorGenerated { depth: 1 });
    app.update();
    let left = app.world_mut().query::<&Npc>().iter(app.world()).count();
    assert_eq!(left, 0);
}
