//! Headless tests: a minimal app in a running run, where each `update()` is one gameplay tick.

use std::time::Duration;

use bevy::time::TimeUpdateStrategy;

use super::api::{PotionShattered, ReturnBlocked};
use super::*;
use crate::content::BaseContentPlugin;
use crate::content::items::{
    FREEZING_POTION, HEALING_POTION, RETURNING_FEATHER, SPOILED_BREW, STRENGTH_POTION,
};
use crate::content::statuses::{FROZEN, POISON, POISONED_BLADE};
use crate::core::CorePlugin;
use crate::core::components::{Faction, Health};
use crate::core::items::{Inventory, InventorySlot};
use crate::core::messages::{
    ApplyStatus, DamageDealt, DamageKind, EntityDied, ItemConsumed, StatXpGained,
};
use crate::core::states::RunState;
use crate::core::stats::{Stat, Stats};
use crate::core::status::StatusEffects;
use crate::core::tower::FloorKind;
use crate::effects::api::{CoatWeaponIntent, PotionIdentified, ThrowItemIntent, UseItemIntent};
use crate::world_gen::api::TravelRequested;

const TICKS_PER_SEC: usize = crate::core::GAMEPLAY_HZ as usize;

/// Collects every message of type `M` so tests can look at them.
#[derive(Resource)]
struct Log<M: Message>(Vec<M>);

fn collect<M: Message + Clone>(mut reader: MessageReader<M>, mut log: ResMut<Log<M>>) {
    log.0.extend(reader.read().cloned());
}

fn log_messages<M: Message + Clone>(app: &mut App) {
    // `Last`: after everything else in the frame, so messages written in `Update` are seen too.
    app.insert_resource(Log::<M>(Vec::new()))
        .add_systems(Last, collect::<M>);
}

fn logged<M: Message + Clone>(app: &App) -> &[M] {
    &app.world().resource::<Log<M>>().0
}

fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        // Combat applies the damage effects request and reports deaths.
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            EffectsPlugin,
            crate::combat::CombatPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / crate::core::GAMEPLAY_HZ,
        )))
        .insert_state(AppState::InRun);
    log_messages::<ItemConsumed>(&mut app);
    log_messages::<PotionIdentified>(&mut app);
    log_messages::<DamageDealt>(&mut app);
    log_messages::<EntityDied>(&mut app);
    log_messages::<StatXpGained>(&mut app);
    log_messages::<TravelRequested>(&mut app);
    log_messages::<ItemUseRefused>(&mut app);
    log_messages::<ChannelInterrupted>(&mut app);
    log_messages::<PotionShattered>(&mut app);
    app.update();
    // Core seeds the run from the clock; a fixed seed makes randomness in these tests (e.g. a
    // throw's aim wobble) the same on every run.
    app.insert_resource(crate::core::rng::RunRng::new(TEST_SEED));
    app
}

/// The run seed of every effects test.
const TEST_SEED: u64 = 7;

fn run(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        app.update();
    }
}

fn bag(items: &[(ItemId, u32)]) -> Inventory {
    Inventory {
        slots: items
            .iter()
            .map(|&(item, amount)| InventorySlot::Stack { item, amount })
            .collect(),
    }
}

fn spawn(app: &mut App, bundle: impl Bundle) -> Entity {
    let entity = app.world_mut().spawn(bundle).id();
    app.update();
    entity
}

fn health(app: &App, entity: Entity) -> f32 {
    app.world().get::<Health>(entity).unwrap().current
}

fn statuses(app: &App, entity: Entity) -> &StatusEffects {
    app.world().get::<StatusEffects>(entity).unwrap()
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(message);
}

#[test]
fn poison_ticks_once_per_second_and_expires() {
    let mut app = test_app();
    let victim = spawn(&mut app, Health::new(100.0));
    send(
        &mut app,
        ApplyStatus {
            target: victim,
            status: POISON,
            seconds: 3.0,
            potency: 2.0,
            charges: None,
            source: None,
        },
    );
    run(&mut app, 1);
    assert!(statuses(&app, victim).has(POISON));

    run(&mut app, 3 * TICKS_PER_SEC + 2);
    assert_eq!(health(&app, victim), 94.0);
    assert!(!statuses(&app, victim).has(POISON), "expired");
    let pulses = logged::<DamageDealt>(&app);
    assert_eq!(pulses.len(), 3);
    assert!(pulses.iter().all(|d| d.kind == DamageKind::Status));
}

#[test]
fn damage_over_time_can_kill() {
    let mut app = test_app();
    let victim = spawn(
        &mut app,
        Health {
            current: 3.0,
            max: 100.0,
        },
    );
    send(
        &mut app,
        ApplyStatus {
            target: victim,
            status: POISON,
            seconds: 10.0,
            potency: 2.0,
            charges: None,
            source: None,
        },
    );
    run(&mut app, 3 * TICKS_PER_SEC);
    // Combat applies the poison damage and handles the death: exactly one `EntityDied`, and the
    // (non-player) victim is despawned.
    let deaths = logged::<EntityDied>(&app);
    assert_eq!(deaths.len(), 1, "dies exactly once");
    assert_eq!(deaths[0].entity, victim);
    assert!(
        app.world().get_entity(victim).is_err(),
        "despawned by combat"
    );
}

#[test]
fn drinking_heals_identifies_once_and_consumes() {
    let mut app = test_app();
    let drinker = spawn(
        &mut app,
        (
            Health {
                current: 50.0,
                max: 100.0,
            },
            bag(&[(HEALING_POTION, 2)]),
        ),
    );
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: HEALING_POTION,
        },
    );
    run(&mut app, 1);
    assert_eq!(health(&app, drinker), 90.0);
    assert!(
        app.world()
            .resource::<RunState>()
            .potions
            .is_identified(HEALING_POTION)
    );

    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: HEALING_POTION,
        },
    );
    run(&mut app, 1);
    assert_eq!(health(&app, drinker), 100.0, "never above max");
    assert_eq!(logged::<ItemConsumed>(&app).len(), 2);
    assert_eq!(
        logged::<PotionIdentified>(&app).len(),
        1,
        "identified only once"
    );
}

#[test]
fn cant_use_what_you_dont_have_or_twice_the_last_one() {
    let mut app = test_app();
    let drinker = spawn(
        &mut app,
        (
            Health {
                current: 10.0,
                max: 100.0,
            },
            bag(&[(HEALING_POTION, 1)]),
        ),
    );
    // Two intents in the same tick, one potion.
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: HEALING_POTION,
        },
    );
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: HEALING_POTION,
        },
    );
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: FREEZING_POTION,
        },
    );
    run(&mut app, 1);
    assert_eq!(health(&app, drinker), 50.0);
    assert_eq!(logged::<ItemConsumed>(&app).len(), 1);
    let reasons: Vec<_> = logged::<ItemUseRefused>(&app)
        .iter()
        .map(|r| r.reason)
        .collect();
    assert_eq!(reasons, [UseRefusal::NotCarried, UseRefusal::NotCarried]);
}

#[test]
fn frozen_characters_cant_drink() {
    let mut app = test_app();
    let drinker = spawn(
        &mut app,
        (
            Health {
                current: 10.0,
                max: 100.0,
            },
            bag(&[(HEALING_POTION, 1)]),
        ),
    );
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: FREEZING_POTION,
        },
    );
    // Drinking a freezing potion freezes you (you don't have one: refused)...
    run(&mut app, 1);
    send(
        &mut app,
        ApplyStatus {
            target: drinker,
            status: FROZEN,
            seconds: 2.0,
            potency: 1.0,
            charges: None,
            source: None,
        },
    );
    run(&mut app, 1);
    // ...and while frozen you can't drink anything.
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: HEALING_POTION,
        },
    );
    run(&mut app, 1);
    assert_eq!(health(&app, drinker), 10.0);
    assert_eq!(
        logged::<ItemUseRefused>(&app).last().map(|r| r.reason),
        Some(UseRefusal::Immobilized)
    );
}

#[test]
fn thrown_freezing_potion_freezes_everything_in_the_splash() {
    let mut app = test_app();
    let thrower = spawn(
        &mut app,
        (
            Health::new(100.0),
            Stats::new([10; 5]),
            bag(&[(FREEZING_POTION, 1)]),
            Transform::default(),
        ),
    );
    let dummy = |x: f32, z: f32| {
        (
            Health::new(50.0),
            Faction::Hostile,
            Transform::from_xyz(x, 0.0, z),
        )
    };
    let near = spawn(&mut app, dummy(3.0, 0.0));
    let also_near = spawn(&mut app, dummy(3.5, 1.0));
    let far = spawn(&mut app, dummy(20.0, 0.0));
    let npc = spawn(
        &mut app,
        (
            Health::new(50.0),
            Faction::Neutral,
            Transform::from_xyz(3.0, 0.0, 0.5),
        ),
    );

    send(
        &mut app,
        ThrowItemIntent {
            thrower,
            item: FREEZING_POTION,
            target: Vec3::new(3.0, 0.0, 0.0),
        },
    );
    run(&mut app, 1);
    assert_eq!(logged::<ItemConsumed>(&app).len(), 1, "used up when thrown");
    assert!(!statuses(&app, near).has(FROZEN), "still flying");

    assert!(logged::<PotionShattered>(&app).is_empty(), "not broken yet");

    run(&mut app, TICKS_PER_SEC);
    assert!(statuses(&app, near).has(FROZEN));
    assert!(statuses(&app, also_near).has(FROZEN));
    assert!(!statuses(&app, far).has(FROZEN));
    let shattered = logged::<PotionShattered>(&app);
    assert_eq!(shattered.len(), 1, "one bottle, one shatter");
    assert!(
        shattered[0].position.distance(Vec3::new(3.0, 0.0, 0.0)) < 0.5,
        "where it landed (the aim spreads a little)"
    );
    assert!(
        !statuses(&app, npc).has(FROZEN),
        "neutral NPCs are left alone"
    );
    assert!(!statuses(&app, thrower).has(FROZEN));
    assert!(
        app.world()
            .resource::<RunState>()
            .potions
            .is_identified(FREEZING_POTION)
    );

    let xp = logged::<StatXpGained>(&app);
    assert_eq!(xp.len(), 2, "Dexterity XP per creature hit");
    assert!(
        xp.iter()
            .all(|x| x.stat == Stat::Dexterity && x.entity == thrower)
    );
    assert_eq!(
        app.world_mut()
            .query::<&ThrownPotion>()
            .iter(app.world())
            .count(),
        0
    );
}

#[test]
fn strength_potion_boosts_effective_strength_until_it_wears_off() {
    let mut app = test_app();
    let drinker = spawn(
        &mut app,
        (
            Health::new(100.0),
            Stats::new([10; 5]),
            bag(&[(STRENGTH_POTION, 1)]),
        ),
    );
    send(
        &mut app,
        UseItemIntent {
            user: drinker,
            item: STRENGTH_POTION,
        },
    );
    run(&mut app, 1);
    let strength = |app: &App| {
        app.world()
            .get::<Stats>(drinker)
            .unwrap()
            .effective(Stat::Strength)
    };
    assert_eq!(strength(&app), 20.0);

    run(&mut app, 61 * TICKS_PER_SEC);
    assert_eq!(strength(&app), 10.0);
}

#[test]
fn coating_works_while_a_window_freezes_the_game() {
    let mut app = test_app();
    let fighter = spawn(&mut app, (Health::new(100.0), bag(&[(SPOILED_BREW, 1)])));
    // What an open window does in single-player (core sets it from `ModalWindow`).
    app.world_mut()
        .resource_mut::<NextState<PauseState>>()
        .set(PauseState::Frozen);
    run(&mut app, 1);
    send(
        &mut app,
        CoatWeaponIntent {
            user: fighter,
            item: SPOILED_BREW,
        },
    );
    app.update(); // one frame, no gameplay tick: the game is frozen
    assert!(statuses(&app, fighter).has(POISONED_BLADE));
    assert_eq!(logged::<ItemConsumed>(&app).len(), 1);
}

#[test]
fn coating_gives_poisoned_hits_until_the_charges_run_out() {
    let mut app = test_app();
    let fighter = spawn(&mut app, (Health::new(100.0), bag(&[(SPOILED_BREW, 1)])));
    let target = spawn(&mut app, Health::new(100.0));

    // A potion without coating effects is refused.
    send(
        &mut app,
        CoatWeaponIntent {
            user: fighter,
            item: HEALING_POTION,
        },
    );
    send(
        &mut app,
        CoatWeaponIntent {
            user: fighter,
            item: SPOILED_BREW,
        },
    );
    run(&mut app, 1);
    let blade = statuses(&app, fighter)
        .active
        .iter()
        .find(|s| s.status == POISONED_BLADE);
    assert_eq!(blade.and_then(|s| s.charges), Some(5));
    assert_eq!(logged::<ItemConsumed>(&app).len(), 1);

    let hit = |kind| DamageDealt {
        source: Some(fighter),
        target,
        amount: 1.0,
        kind,
    };
    // Spells don't trigger the coating; weapon hits do.
    send(&mut app, hit(DamageKind::Ability));
    run(&mut app, 1);
    assert!(!statuses(&app, target).has(POISON));
    for _ in 0..5 {
        send(&mut app, hit(DamageKind::Attack));
        run(&mut app, 1);
    }
    assert!(statuses(&app, target).has(POISON));
    assert!(
        !statuses(&app, fighter).has(POISONED_BLADE),
        "5 charges used up"
    );
}

/// A run positioned on a normal floor below the first city, and that city's depth.
fn below_a_city(app: &mut App) -> u32 {
    let mut run = app.world_mut().resource_mut::<RunState>();
    let city = (0..run.plan.floors.len())
        .find(|&d| run.plan.floors[d].kind == FloorKind::City)
        .expect("the plan has a city") as u32;
    run.depth = city + 1;
    city
}

#[test]
fn returning_feather_channels_then_travels() {
    let mut app = test_app();
    let city = below_a_city(&mut app);
    let player = spawn(
        &mut app,
        (Health::new(100.0), bag(&[(RETURNING_FEATHER, 1)])),
    );
    send(
        &mut app,
        UseItemIntent {
            user: player,
            item: RETURNING_FEATHER,
        },
    );
    run(&mut app, 1);
    assert!(app.world().get::<Channeling>(player).is_some());

    run(&mut app, 2 * TICKS_PER_SEC);
    assert!(
        logged::<TravelRequested>(&app).is_empty(),
        "still channeling"
    );
    run(&mut app, TICKS_PER_SEC + 2);
    assert_eq!(
        logged::<TravelRequested>(&app)
            .iter()
            .map(|t| t.depth)
            .collect::<Vec<_>>(),
        [city]
    );
    assert_eq!(logged::<ItemConsumed>(&app).len(), 1);
    assert!(app.world().get::<Channeling>(player).is_none());
}

#[test]
fn damage_interrupts_the_feather_and_keeps_it() {
    let mut app = test_app();
    below_a_city(&mut app);
    let player = spawn(
        &mut app,
        (Health::new(100.0), bag(&[(RETURNING_FEATHER, 1)])),
    );
    send(
        &mut app,
        UseItemIntent {
            user: player,
            item: RETURNING_FEATHER,
        },
    );
    run(&mut app, TICKS_PER_SEC);
    send(
        &mut app,
        DamageDealt {
            source: None,
            target: player,
            amount: 5.0,
            kind: DamageKind::Attack,
        },
    );
    run(&mut app, 3 * TICKS_PER_SEC);
    assert_eq!(logged::<ChannelInterrupted>(&app).len(), 1);
    assert!(logged::<TravelRequested>(&app).is_empty());
    assert!(
        logged::<ItemConsumed>(&app).is_empty(),
        "the feather is kept"
    );
}

#[test]
fn no_feather_on_boss_floors_or_without_a_city() {
    let mut app = test_app();
    let player = spawn(
        &mut app,
        (Health::new(100.0), bag(&[(RETURNING_FEATHER, 2)])),
    );
    // The hub (depth 0) has no city above it.
    send(
        &mut app,
        UseItemIntent {
            user: player,
            item: RETURNING_FEATHER,
        },
    );
    run(&mut app, 1);

    let boss_floor = {
        let run = app.world().resource::<RunState>();
        (0..run.plan.floors.len())
            .find(|&d| run.plan.floors[d].kind == FloorKind::Boss)
            .expect("the plan has a boss") as u32
    };
    app.world_mut().resource_mut::<RunState>().depth = boss_floor;
    send(
        &mut app,
        UseItemIntent {
            user: player,
            item: RETURNING_FEATHER,
        },
    );
    run(&mut app, 1);

    let reasons: Vec<_> = logged::<ItemUseRefused>(&app)
        .iter()
        .map(|r| r.reason)
        .collect();
    assert_eq!(
        reasons,
        [
            UseRefusal::CantReturn(ReturnBlocked::NoCity),
            UseRefusal::CantReturn(ReturnBlocked::BossFloor)
        ]
    );
    assert!(app.world().get::<Channeling>(player).is_none());
}

#[test]
fn nothing_ticks_while_paused() {
    let mut app = test_app();
    let victim = spawn(&mut app, Health::new(100.0));
    send(
        &mut app,
        ApplyStatus {
            target: victim,
            status: POISON,
            seconds: 5.0,
            potency: 2.0,
            charges: None,
            source: None,
        },
    );
    run(&mut app, 1);
    app.world_mut()
        .write_message(crate::core::messages::PauseRequested { paused: true });
    run(&mut app, 3 * TICKS_PER_SEC);
    assert_eq!(health(&app, victim), 100.0);
    assert!(statuses(&app, victim).has(POISON));
}
