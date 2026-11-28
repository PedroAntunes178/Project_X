//! Headless tests of the combat systems: a real app with the base content, stepped one fixed
//! tick per `update()`.

use std::time::Duration;

use bevy::time::TimeUpdateStrategy;

use super::api::AbilityCast;
use super::*;
use crate::content::BaseContentPlugin;
use crate::content::abilities::{ARCANE_BOLT, POWER_STRIKE};
use crate::content::items::{STAFF_ITEM, SWORD_ITEM};
use crate::content::statuses::FROZEN;
use crate::core::CorePlugin;
use crate::core::abilities::Inscription;
use crate::core::components::{Armor, Health, Player, Weapon};
use crate::core::equipment::ActiveGear;
use crate::core::grid::{FloorGrid, Terrain};
use crate::core::ids::ItemId;
use crate::core::items::{Equipment, ItemDef, ItemInstance, ItemKind, WeaponStats};
use crate::core::messages::{
    AbilitySlot, AttackIntent, AttackStarted, AttackTarget, DamageDealt, DamageKind, EntityDied,
    MoveToIntent, RunEnded, StatXpGained, UseAbilityIntent,
};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::states::AppState;
use crate::core::stats::{Stat, Stats};
use crate::core::status::{ActiveStatus, StatusEffects};

/// Every message combat writes (or that we want to look at), collected after each tick.
#[derive(Resource, Default)]
struct Log {
    started: Vec<AttackStarted>,
    dealt: Vec<DamageDealt>,
    died: Vec<EntityDied>,
    ended: Vec<RunEnded>,
    moves: Vec<MoveToIntent>,
    stat_xp: Vec<StatXpGained>,
    casts: Vec<AbilityCast>,
}

#[allow(clippy::too_many_arguments)]
fn collect(
    mut log: ResMut<Log>,
    mut started: MessageReader<AttackStarted>,
    mut dealt: MessageReader<DamageDealt>,
    mut died: MessageReader<EntityDied>,
    mut ended: MessageReader<RunEnded>,
    mut moves: MessageReader<MoveToIntent>,
    mut stat_xp: MessageReader<StatXpGained>,
    mut casts: MessageReader<AbilityCast>,
) {
    log.started.extend(started.read().copied());
    log.dealt.extend(dealt.read().copied());
    log.died.extend(died.read().copied());
    log.ended.extend(ended.read().cloned());
    log.moves.extend(moves.read().copied());
    log.stat_xp.extend(stat_xp.read().copied());
    log.casts.extend(casts.read().copied());
}

/// A headless app in a running run with a flat 9×9 floor.
fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        .add_plugins((CorePlugin, BaseContentPlugin, CombatPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / crate::core::GAMEPLAY_HZ,
        )))
        .init_resource::<Log>()
        .add_systems(FixedUpdate, collect.after(CombatSystems))
        .insert_state(AppState::InRun);
    let mut grid = FloorGrid::lattice(1, 9, 9);
    for point in &mut grid.points {
        point.terrain = Terrain::Ground;
    }
    grid.finish();
    app.insert_resource(grid);
    app.update();
    app
}

fn run_secs(app: &mut App, seconds: f32) {
    for _ in 0..(seconds * crate::core::GAMEPLAY_HZ as f32).ceil() as usize {
        app.update();
    }
}

fn weapon_stats(app: &App, item: ItemId) -> WeaponStats {
    match &app
        .world()
        .resource::<Registry<ItemDef>>()
        .get(item)
        .unwrap()
        .kind
    {
        ItemKind::Weapon(info) => info.stats,
        _ => unreachable!(),
    }
}

/// A player holding `item` (active), with `spell` inscribed in its first active slot.
fn spawn_player(
    app: &mut App,
    item: ItemId,
    spell: Option<crate::core::ids::AbilityId>,
    at: Vec3,
) -> Entity {
    let def = app
        .world()
        .resource::<Registry<ItemDef>>()
        .get(item)
        .unwrap();
    let mut instance = ItemInstance::from_def(def);
    if let Some(spell) = spell {
        instance.active_inscriptions[0] = Inscription::Ability(spell);
    }
    let stats = weapon_stats(app, item);
    app.world_mut()
        .spawn((
            Player,
            Faction::Player,
            Health::new(100.0),
            Stats::new([10; 5]),
            Skills::default(),
            Weapon(stats),
            Equipment {
                weapon: Some(instance),
                ..default()
            },
            ActiveGear {
                weapon: true,
                ..default()
            },
            Transform::from_translation(at),
        ))
        .id()
}

fn set_dexterity(app: &mut App, player: Entity, value: u32) {
    let mut stats = app.world_mut().get_mut::<Stats>(player).unwrap();
    stats.trained[Stat::Dexterity.index()].value = value;
}

fn spawn_target(app: &mut App, faction: Faction, health: f32, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((
            faction,
            Health::new(health),
            Transform::from_translation(at),
        ))
        .id()
}

fn attack(app: &mut App, attacker: Entity, target: AttackTarget) {
    app.world_mut()
        .write_message(AttackIntent { attacker, target });
}

fn damage_to(app: &App, target: Entity) -> Vec<DamageDealt> {
    app.world()
        .resource::<Log>()
        .dealt
        .iter()
        .filter(|d| d.target == target)
        .copied()
        .collect()
}

#[test]
fn sword_attacks_on_cooldown_until_the_target_dies() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let dummy = spawn_target(&mut app, Faction::Hostile, 25.0, Vec3::new(0.0, 0.0, 1.2));
    attack(&mut app, player, AttackTarget::Entity(dummy));
    run_secs(&mut app, 3.0);

    let log = app.world().resource::<Log>();
    let hits = damage_to(&app, dummy);
    // ~10 damage per hit (more on a crit): the dummy dies on the 2nd or 3rd hit.
    assert!((2..=3).contains(&hits.len()), "hits: {hits:?}");
    assert!(
        hits.iter()
            .all(|h| h.kind == DamageKind::Attack && h.source == Some(player))
    );
    let total: f32 = hits.iter().map(|h| h.amount).sum();
    assert!((total - 25.0).abs() < 1e-3, "damage reported = health lost");
    // Attacks are spaced by the cooldown.
    let starts: Vec<_> = log
        .started
        .iter()
        .filter(|s| s.attacker == player)
        .collect();
    assert_eq!(starts.len(), hits.len(), "no attacks after the target died");
    assert!(starts.iter().all(|s| s.windup_secs > 0.0));
    // Killed, credited and despawned.
    assert_eq!(log.died.len(), 1);
    assert_eq!(log.died[0].entity, dummy);
    assert_eq!(log.died[0].killer, Some(player));
    assert!(app.world().get_entity(dummy).is_err());
    // Melee hits train Strength.
    assert!(
        log.stat_xp
            .iter()
            .any(|x| x.entity == player && x.stat == Stat::Strength)
    );
    // The order ended with the target.
    assert!(app.world().get::<AttackOrder>(player).is_none());
}

#[test]
fn cooldown_limits_attack_rate() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let dummy = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 1.0),
    );
    attack(&mut app, player, AttackTarget::Entity(dummy));
    run_secs(&mut app, 1.0);
    // Sword cooldown 0.6 s (Agility 10 barely changes it): attacks at ~0 s and ~0.6 s.
    let starts = app.world().resource::<Log>().started.len();
    assert_eq!(starts, 2);
}

#[test]
fn factions_decide_valid_targets() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let villager = spawn_target(&mut app, Faction::Neutral, 50.0, Vec3::new(0.0, 0.0, 1.0));
    let critter = spawn_target(&mut app, Faction::Passive, 50.0, Vec3::new(0.3, 0.0, 1.0));
    let friend = spawn_target(&mut app, Faction::Player, 50.0, Vec3::new(-0.3, 0.0, 1.0));

    // Ordering an attack on a neutral NPC does nothing.
    attack(&mut app, player, AttackTarget::Entity(villager));
    run_secs(&mut app, 0.5);
    assert!(app.world().resource::<Log>().started.is_empty());
    assert!(app.world().get::<AttackOrder>(player).is_none());

    // Hunting the passive critter: the arc hits it, but not the villager or the other player
    // standing right next to it.
    attack(&mut app, player, AttackTarget::Entity(critter));
    run_secs(&mut app, 0.5);
    assert!(!damage_to(&app, critter).is_empty());
    assert!(damage_to(&app, villager).is_empty());
    assert!(damage_to(&app, friend).is_empty());
}

#[test]
fn walks_into_range_then_stops() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let far = Vec3::new(0.0, 0.0, 6.0);
    let dummy = spawn_target(&mut app, Faction::Hostile, 50.0, far);
    attack(&mut app, player, AttackTarget::Entity(dummy));
    run_secs(&mut app, 0.2);
    {
        let log = app.world().resource::<Log>();
        assert_eq!(log.moves.len(), 1, "one move order, not one per tick");
        assert_eq!(log.moves[0].entity, player);
        assert_eq!(log.moves[0].destination, far);
        assert!(log.started.is_empty(), "out of range: no attack yet");
    }

    // Pretend movement brought us close: combat stops us and attacks. Its own "stop" move
    // order must not cancel the attack.
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation = Vec3::new(0.0, 0.0, 4.6);
    run_secs(&mut app, 0.5);
    let log = app.world().resource::<Log>();
    assert_eq!(log.moves.len(), 2);
    assert_eq!(log.moves[1].destination, Vec3::new(0.0, 0.0, 4.6));
    assert!(!log.started.is_empty());
    assert!(!damage_to(&app, dummy).is_empty());
    assert!(app.world().get::<AttackOrder>(player).is_some());
}

/// Bug 1 of the first playtest: the player on a ledge above a skeleton stopped (close enough on
/// the ground) and swung forever, but melee can't hit that far down, so nothing ever landed.
/// Melee range now includes the height rule, so the attacker keeps walking instead.
#[test]
fn melee_does_not_stop_to_swing_at_a_target_far_below() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::new(0.0, 1.6, 0.0));
    let below = Vec3::new(0.0, 0.0, 1.2);
    let dummy = spawn_target(&mut app, Faction::Hostile, 50.0, below);
    attack(&mut app, player, AttackTarget::Entity(dummy));
    run_secs(&mut app, 1.0);
    let log = app.world().resource::<Log>();
    assert!(log.started.is_empty(), "no swings that can't land");
    assert_eq!(log.moves.len(), 1, "it walks towards the target instead");
    assert_eq!(log.moves[0].destination, below);

    // On the same level it attacks right away.
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation = Vec3::ZERO;
    run_secs(&mut app, 0.5);
    assert!(!damage_to(&app, dummy).is_empty());
}

/// Bug 7: "where to stand" and "close enough to attack" are one rule with hysteresis, so an
/// attacker at the edge of its reach doesn't step in and out of range every tick.
#[test]
fn attack_range_has_hysteresis() {
    let app = test_app();
    let sword = weapon_stats(&app, SWORD_ITEM);
    let reach = rules::attack_reach(&sword, 10.0);
    let at = |d: f32| Vec3::new(0.0, 0.0, d);
    let in_range =
        |d, holding| rules::in_attack_range(Vec3::ZERO, at(d), &sword, 10.0, holding, || true);
    // Walking in: stop only once well inside the reach...
    assert!(!in_range(reach - 0.1, false));
    assert!(in_range(reach - rules::APPROACH_MARGIN, false));
    // ...then keep swinging until the target is really out of reach.
    assert!(in_range(reach - 0.1, true));
    assert!(!in_range(reach + 0.1, true));
    // The swing itself reaches as far as "keep swinging" says.
    assert!(rules::in_melee_arc(
        Vec3::ZERO,
        at(1.0),
        sword.range,
        100.0,
        at(reach - 0.01)
    ));
    // Too far up or down never counts for melee.
    let above = Vec3::new(0.0, 1.6, 1.0);
    assert!(!rules::in_attack_range(
        Vec3::ZERO,
        above,
        &sword,
        10.0,
        true,
        || true
    ));
}

#[test]
fn a_move_order_cancels_the_attack() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let dummy = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 1.0),
    );
    attack(&mut app, player, AttackTarget::Entity(dummy));
    run_secs(&mut app, 0.1);
    app.world_mut().write_message(MoveToIntent {
        entity: player,
        destination: Vec3::new(5.0, 0.0, 0.0),
    });
    run_secs(&mut app, 2.0);
    // The first swing was cancelled mid-windup and no new one started.
    assert_eq!(app.world().resource::<Log>().started.len(), 1);
    assert!(damage_to(&app, dummy).is_empty());
    assert!(app.world().get::<AttackOrder>(player).is_none());
}

#[test]
fn point_attack_swings_once() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let dummy = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 1.0),
    );
    attack(
        &mut app,
        player,
        AttackTarget::Point(Vec3::new(0.0, 0.0, 2.0)),
    );
    run_secs(&mut app, 2.0);
    assert_eq!(app.world().resource::<Log>().started.len(), 1);
    assert_eq!(damage_to(&app, dummy).len(), 1);
}

#[test]
fn staff_projectile_hits_the_first_target_only() {
    let mut app = test_app();
    let player = spawn_player(&mut app, STAFF_ITEM, None, Vec3::new(0.0, 0.0, -4.0));
    // Very high Dexterity: almost no aim spread, so the shot can't miss by chance.
    set_dexterity(&mut app, player, 999);
    let near = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 0.0),
    );
    let far = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 3.0),
    );
    attack(
        &mut app,
        player,
        AttackTarget::Point(Vec3::new(0.0, 0.0, 3.0)),
    );
    run_secs(&mut app, 1.5);

    let hits = damage_to(&app, near);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, DamageKind::Attack);
    assert!(
        damage_to(&app, far).is_empty(),
        "the bolt stops at the first target"
    );
    let log = app.world().resource::<Log>();
    assert!(
        log.stat_xp
            .iter()
            .any(|x| x.entity == player && x.stat == Stat::Dexterity)
    );
    let mut projectiles = app.world_mut().query::<&Projectile>();
    assert_eq!(projectiles.iter(app.world()).count(), 0);
}

#[test]
fn projectiles_despawn_off_the_floor() {
    let mut app = test_app();
    // Shoot from the edge of the 9×9 floor (points at x = -8..8) out into the void. With
    // Dexterity 999 the bolt's range is 12 m, so without the floor check it would fly to x = 19;
    // `ground_height` gives up finding a floor around x = 14.
    let player = spawn_player(&mut app, STAFF_ITEM, None, Vec3::new(7.0, 0.0, 0.0));
    set_dexterity(&mut app, player, 999);
    attack(
        &mut app,
        player,
        AttackTarget::Point(Vec3::new(50.0, 0.0, 0.0)),
    );
    let mut projectiles = app.world_mut().query::<(&Projectile, &Transform)>();
    let mut seen = false;
    for _ in 0..120 {
        app.update();
        for (_, transform) in projectiles.iter(app.world()) {
            seen = true;
            assert!(
                transform.translation.x < 14.5,
                "still alive at {}",
                transform.translation
            );
        }
    }
    assert!(seen);
    assert_eq!(projectiles.iter(app.world()).count(), 0);
}

#[test]
fn armor_and_damage_requests() {
    let mut app = test_app();
    let target = spawn_target(&mut app, Faction::Hostile, 100.0, Vec3::ZERO);
    app.world_mut().entity_mut(target).insert(Armor(3.0));
    app.world_mut().write_message(DamageRequested {
        source: None,
        target,
        amount: 10.0,
        kind: DamageKind::Thrown,
        trains: None,
    });
    run_secs(&mut app, 0.1);
    let hits = damage_to(&app, target);
    assert_eq!(hits.len(), 1);
    assert!((hits[0].amount - 7.0).abs() < 1e-4);
    assert_eq!(hits[0].kind, DamageKind::Thrown);
    assert!((app.world().get::<Health>(target).unwrap().current - 93.0).abs() < 1e-4);
}

#[test]
fn frozen_attackers_do_nothing() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    app.world_mut().entity_mut(player).insert(StatusEffects {
        active: vec![ActiveStatus {
            status: FROZEN,
            remaining_secs: 10.0,
            potency: 1.0,
            charges: None,
        }],
    });
    let dummy = spawn_target(&mut app, Faction::Hostile, 50.0, Vec3::new(0.0, 0.0, 1.0));
    attack(&mut app, player, AttackTarget::Entity(dummy));
    app.world_mut().write_message(UseAbilityIntent {
        caster: player,
        slot: AbilitySlot::Weapon(0),
        target: Vec3::Z,
    });
    run_secs(&mut app, 1.0);
    let log = app.world().resource::<Log>();
    assert!(log.started.is_empty());
    assert!(log.casts.is_empty());

    // Thawed: the order is still there and resumes.
    app.world_mut()
        .get_mut::<StatusEffects>(player)
        .unwrap()
        .active
        .clear();
    run_secs(&mut app, 0.5);
    assert!(!damage_to(&app, dummy).is_empty());
}

#[test]
fn power_strike_needs_its_requirements_and_respects_cooldown() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, Some(POWER_STRIKE), Vec3::ZERO);
    let dummy = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let cast = |app: &mut App| {
        app.world_mut().write_message(UseAbilityIntent {
            caster: player,
            slot: AbilitySlot::Weapon(0),
            target: Vec3::new(0.0, 0.0, 1.0),
        });
        run_secs(app, 0.5);
    };

    // Strength 10 < 12: greyed out, nothing happens.
    cast(&mut app);
    assert!(app.world().resource::<Log>().casts.is_empty());

    // A temporary +2 Strength unlocks it.
    app.world_mut().get_mut::<Stats>(player).unwrap().status[Stat::Strength.index()] = 2.0;
    cast(&mut app);
    {
        let log = app.world().resource::<Log>();
        assert_eq!(log.casts.len(), 1);
        assert_eq!(log.casts[0].behavior, "power_strike");
        let hits = damage_to(&app, dummy);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, DamageKind::Ability);
        // 2.5 × the sword's 10 damage, minus nothing: well above a basic swing.
        assert!(hits[0].amount > 20.0, "{}", hits[0].amount);
        assert!(
            log.stat_xp
                .iter()
                .any(|x| x.entity == player && x.stat == Stat::Magic)
        );
        assert!(
            !log.started.is_empty(),
            "casts send AttackStarted for the animation"
        );
    }

    // Cooling down (6 s): the second press does nothing.
    cast(&mut app);
    assert_eq!(app.world().resource::<Log>().casts.len(), 1);
    let cooldowns = app.world().get::<AbilityCooldowns>(player).unwrap();
    assert!(!cooldowns.is_ready(AbilitySlot::Weapon(0)));

    // An inactive weapon disables its inscriptions.
    run_secs(&mut app, 7.0);
    app.world_mut()
        .get_mut::<ActiveGear>(player)
        .unwrap()
        .weapon = false;
    cast(&mut app);
    assert_eq!(app.world().resource::<Log>().casts.len(), 1);
}

#[test]
fn arcane_bolt_flies_and_hits() {
    let mut app = test_app();
    let player = spawn_player(
        &mut app,
        STAFF_ITEM,
        Some(ARCANE_BOLT),
        Vec3::new(0.0, 0.0, -4.0),
    );
    app.world_mut().get_mut::<Stats>(player).unwrap().status[Stat::Magic.index()] = 5.0;
    let dummy = spawn_target(
        &mut app,
        Faction::Hostile,
        10_000.0,
        Vec3::new(0.0, 0.0, 2.0),
    );
    app.world_mut().write_message(UseAbilityIntent {
        caster: player,
        slot: AbilitySlot::Weapon(0),
        target: Vec3::new(0.0, 0.0, 2.0),
    });
    run_secs(&mut app, 1.0);
    let hits = damage_to(&app, dummy);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, DamageKind::Ability);
}

#[test]
fn monsters_hit_players_and_the_last_player_death_ends_the_run() {
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    app.world_mut().get_mut::<Health>(player).unwrap().current = 5.0;
    let monster = app
        .world_mut()
        .spawn((
            Faction::Hostile,
            Health::new(50.0),
            Name::new("Stone Warden"),
            Weapon(WeaponStats {
                damage: 10.0,
                cooldown: 1.0,
                range: 1.6,
                style: crate::core::items::AttackStyle::Melee { arc_degrees: 90.0 },
            }),
            Transform::from_xyz(0.0, 0.0, 1.0),
        ))
        .id();
    attack(&mut app, monster, AttackTarget::Point(Vec3::ZERO));
    run_secs(&mut app, 1.0);

    let log = app.world().resource::<Log>();
    assert_eq!(log.died.len(), 1);
    assert_eq!(log.died[0].entity, player);
    assert_eq!(log.died[0].killer, Some(monster));
    assert_eq!(log.ended.len(), 1);
    assert!(!log.ended[0].victory);
    assert_eq!(log.ended[0].cause.as_deref(), Some("Slain by Stone Warden"));
    // Players stay (marked `Dead`), monsters don't get XP messages from combat.
    assert!(app.world().get::<Dead>(player).is_some());
    assert!(log.stat_xp.is_empty());
    // Dead players can't be hit again or attack.
    attack(&mut app, monster, AttackTarget::Point(Vec3::ZERO));
    attack(&mut app, player, AttackTarget::Entity(monster));
    run_secs(&mut app, 2.0);
    assert_eq!(app.world().resource::<Log>().died.len(), 1);
    assert!(damage_to(&app, monster).is_empty());
}

/// Task 36: a dodging player can't be hit during the immunity window in the middle of the
/// dodge, but can be before and after it; damage over time still ticks.
#[test]
fn dodging_is_immune_only_in_the_middle_of_the_motion() {
    use crate::player::api::{DodgeMove, Dodging};
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let roll = DodgeMove::DEFAULT; // 0.45 s, immune from 0.125 to 0.325 s
    let hit = |app: &mut App, elapsed: f32, kind: DamageKind| {
        app.world_mut().entity_mut(player).insert(Dodging {
            dodge: roll,
            direction: Vec3::X,
            elapsed,
        });
        app.world_mut().resource_mut::<Log>().dealt.clear();
        app.world_mut().write_message(DamageRequested {
            source: None,
            target: player,
            amount: 5.0,
            kind,
            trains: None,
        });
        app.update();
        !damage_to(app, player).is_empty()
    };
    assert!(hit(&mut app, 0.0, DamageKind::Attack), "too early");
    assert!(!hit(&mut app, 0.2, DamageKind::Attack), "in the window");
    assert!(!hit(&mut app, 0.2, DamageKind::Thrown), "in the window");
    assert!(hit(&mut app, 0.2, DamageKind::Status), "poison still ticks");
    assert!(hit(&mut app, 0.4, DamageKind::Attack), "too late");
}

/// Task 36: a dodge cancels the attack order and its windup, and nothing new starts during it.
#[test]
fn a_dodge_cancels_attacks_and_blocks_new_ones() {
    use crate::player::api::{DodgeMove, DodgeStarted, Dodging};
    let mut app = test_app();
    let player = spawn_player(&mut app, SWORD_ITEM, None, Vec3::ZERO);
    let monster = spawn_target(&mut app, Faction::Hostile, 1000.0, Vec3::new(1.0, 0.0, 0.0));
    attack(&mut app, player, AttackTarget::Entity(monster));
    run_secs(&mut app, 0.05);
    assert!(app.world().get::<attack::AttackOrder>(player).is_some());

    let dodging = Dodging {
        dodge: DodgeMove::DEFAULT,
        direction: Vec3::NEG_X,
        elapsed: 0.0,
    };
    app.world_mut().entity_mut(player).insert(dodging);
    app.world_mut().write_message(DodgeStarted {
        entity: player,
        dodge: dodging.dodge,
        direction: dodging.direction,
    });
    app.update();
    let world = app.world();
    assert!(world.get::<attack::AttackOrder>(player).is_none());
    assert!(world.get::<attack::Windup>(player).is_none());

    // A new attack order waits: no swing while `Dodging` is on.
    attack(&mut app, player, AttackTarget::Entity(monster));
    app.world_mut().resource_mut::<Log>().started.clear();
    run_secs(&mut app, 0.5);
    assert!(app.world().resource::<Log>().started.is_empty());
    // Once the dodge is over, it attacks.
    app.world_mut().entity_mut(player).remove::<Dodging>();
    run_secs(&mut app, 1.0);
    assert!(!app.world().resource::<Log>().started.is_empty());
}
