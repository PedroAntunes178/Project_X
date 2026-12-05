//! Tests for runes: the pure rules first (slot matching, ink cost, blind outcome distribution),
//! then reading, inscribing and ability behaviours in a headless app.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use rand::RngExt;

use super::api::*;
use super::behaviours::{
    WITHERING_DAMAGE, WITHERING_FLOOR, WITHERING_INTERVAL, withering_curses, withering_drain,
};
use super::rules::{pick_curse, pick_mishap};
use super::*;
use crate::combat::CombatPlugin;
use crate::content::BaseContentPlugin;
use crate::content::abilities::{
    ARCANE_BOLT, BATTLE_CRY, CURSE_OF_FRAILTY, CURSE_OF_WITHERING, FROST_NOVA, POWER_STRIKE,
    STONESKIN, WHIRLWIND,
};
use crate::content::items::{
    RUNE_INK, RUNE_POWER_STRIKE, RUNE_WHIRLWIND, STAFF_ITEM, STEEL_PLATE, SWORD_ITEM, TRAVELER_GARB,
};
use crate::content::skills::{RUNE_INSCRIBING, RUNE_READING};
use crate::core::CorePlugin;
use crate::core::abilities::{AbilityDef, AbilityKind, Inscription};
use crate::core::components::{Faction, Health, Interactable, Player, Station, Weapon};
use crate::core::difficulty::{FIELD_BLIND_INSCRIBE_RISK, FIELD_EXTRA_INK};
use crate::core::equipment::{ActiveGear, EquipSlot};
use crate::core::grid::{FloorGrid, StationKind, StationQuality, Terrain};
use crate::core::ids::{AbilityId, ItemId};
use crate::core::items::{
    Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind,
};
use crate::core::messages::{
    AbilitySlot, ApplyStatus, DamageDealt, ItemConsumed, SkillXpGained, UseAbilityIntent,
};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::skills::{SkillProgress, Skills};
use crate::core::states::{AppState, RunState};
use crate::core::stats::{Stat, Stats};
use crate::inventory::InventoryPlugin;
use crate::progression::api::{BlindInscribeOutcome, blind_inscribe_chances};

const Q: RuneSlot = RuneSlot::new(EquipSlot::Weapon, AbilityKind::Active, 0);
const ARMOR_E: RuneSlot = RuneSlot::new(EquipSlot::Armor, AbilityKind::Active, 0);
const ARMOR_P1: RuneSlot = RuneSlot::new(EquipSlot::Armor, AbilityKind::Passive, 0);

fn content() -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    app
}

fn instance(app: &App, item: ItemId) -> ItemInstance {
    ItemInstance::from_def(
        app.world()
            .resource::<Registry<ItemDef>>()
            .get(item)
            .unwrap(),
    )
}

// ------------------------------------------------------------------ pure rules

#[test]
fn slots_match_family_kind_and_count() {
    let app = content();
    let items = app.world().resource::<Registry<ItemDef>>();
    let abilities = app.world().resource::<Registry<AbilityDef>>();
    let ability = |id| abilities.get(id).unwrap();
    let item = |id| items.get(id).unwrap();

    // Weapon-family actives only fit their family's active slots.
    assert!(fits_slot(ability(POWER_STRIKE), item(SWORD_ITEM), Q));
    assert!(fits_slot(ability(WHIRLWIND), item(SWORD_ITEM), Q));
    assert!(!fits_slot(ability(POWER_STRIKE), item(STAFF_ITEM), Q));
    assert!(fits_slot(ability(ARCANE_BOLT), item(STAFF_ITEM), Q));
    // The starting weapons have one active slot (Q) and no W.
    let w = RuneSlot::new(EquipSlot::Weapon, AbilityKind::Active, 1);
    assert!(!fits_slot(ability(POWER_STRIKE), item(SWORD_ITEM), w));
    // An armor ability never goes on a weapon, and a weapon one never on armor.
    assert!(!fits_slot(ability(STONESKIN), item(SWORD_ITEM), Q));
    assert!(!fits_slot(
        ability(POWER_STRIKE),
        item(STEEL_PLATE),
        ARMOR_E
    ));
    // Kind must match: Stoneskin is passive, Battle Cry active.
    assert!(fits_slot(ability(STONESKIN), item(STEEL_PLATE), ARMOR_P1));
    assert!(!fits_slot(ability(STONESKIN), item(STEEL_PLATE), ARMOR_E));
    assert!(fits_slot(ability(BATTLE_CRY), item(STEEL_PLATE), ARMOR_E));
    assert!(!fits_slot(ability(BATTLE_CRY), item(STEEL_PLATE), ARMOR_P1));
    // Basic armor has no slots at all.
    assert!(!fits_slot(
        ability(STONESKIN),
        item(TRAVELER_GARB),
        ARMOR_P1
    ));
    // The slot's item must be the right equipment slot.
    assert!(!fits_slot(ability(STONESKIN), item(STEEL_PLATE), Q));
    // Curses fit anything, active or passive.
    for slot in [ARMOR_E, ARMOR_P1] {
        assert!(fits_slot(
            ability(CURSE_OF_FRAILTY),
            item(STEEL_PLATE),
            slot
        ));
    }
    assert!(fits_slot(ability(CURSE_OF_WITHERING), item(STAFF_ITEM), Q));
}

#[test]
fn matching_slots_lists_the_equipped_slots_an_ability_fits() {
    let app = content();
    let items = app.world().resource::<Registry<ItemDef>>();
    let abilities = app.world().resource::<Registry<AbilityDef>>();
    let mut plate = instance(&app, STEEL_PLATE);
    plate.passive_inscriptions[1] = Inscription::Ability(STONESKIN);
    let equipment = Equipment {
        weapon: Some(instance(&app, SWORD_ITEM)),
        armor: Some(plate),
        backpack: None,
    };
    let slots = |id| matching_slots(abilities.get(id).unwrap(), &equipment, items);

    assert_eq!(slots(POWER_STRIKE), vec![(Q, Inscription::Empty)]);
    assert!(slots(ARCANE_BOLT).is_empty(), "no staff equipped");
    assert_eq!(slots(BATTLE_CRY), vec![(ARMOR_E, Inscription::Empty)]);
    assert_eq!(
        slots(STONESKIN),
        vec![
            (ARMOR_P1, Inscription::Empty),
            (
                RuneSlot::new(EquipSlot::Armor, AbilityKind::Passive, 1),
                Inscription::Ability(STONESKIN)
            ),
        ]
    );
    // A curse fits all four slots (sword Q, plate E and both plate passives).
    assert_eq!(slots(CURSE_OF_FRAILTY).len(), 4);
}

#[test]
fn ink_cost_follows_tier_skill_and_station() {
    // Tier × 2, minus one per 5 Rune Inscribing levels above 1, at least 1.
    assert_eq!(ink_cost(1, 1, StationQuality::City), 2);
    assert_eq!(ink_cost(2, 1, StationQuality::City), 4);
    assert_eq!(ink_cost(2, 6, StationQuality::City), 3);
    assert_eq!(ink_cost(1, 50, StationQuality::City), 1, "never free");
    // An ancient rune stone always costs extra.
    for (tier, level) in [(1, 1), (2, 6), (1, 50)] {
        assert_eq!(
            ink_cost(tier, level, StationQuality::Field),
            ink_cost(tier, level, StationQuality::City) + FIELD_EXTRA_INK
        );
    }
}

/// For a fixed seed, blind inscribing a tier-1 rune with both skills at 1 lands close to the
/// promised split (50% success; failures 50/30/20 shatter/backfire/curse), and the same seed
/// always gives the same outcomes.
#[test]
fn blind_outcome_distribution_for_a_fixed_seed() {
    const ROLLS: usize = 20_000;
    let tally = |quality| {
        let chances = blind_chances(1, 1, 1, quality);
        let mut rng = RunRng::new(1234).fork("runes");
        let mut counts = [0usize; 4];
        let mut first = Vec::new();
        for i in 0..ROLLS {
            let outcome = chances.outcome(rng.random::<f32>());
            if i < 20 {
                first.push(outcome);
            }
            counts[match outcome {
                BlindInscribeOutcome::Success => 0,
                BlindInscribeOutcome::Shatter => 1,
                BlindInscribeOutcome::Backfire => 2,
                BlindInscribeOutcome::Curse => 3,
            }] += 1;
        }
        (counts.map(|c| c as f32 / ROLLS as f32), first)
    };

    let (city, first_a) = tally(StationQuality::City);
    let expected = [0.5, 0.25, 0.15, 0.10];
    for (got, want) in city.iter().zip(expected) {
        assert!((got - want).abs() < 0.015, "city: {city:?} vs {expected:?}");
    }
    // Same seed, same outcomes.
    let (_, first_b) = tally(StationQuality::City);
    assert_eq!(first_a, first_b);

    // A field rune stone moves FIELD_BLIND_INSCRIBE_RISK from success to the failures.
    let (field, _) = tally(StationQuality::Field);
    let want = 0.5 - FIELD_BLIND_INSCRIBE_RISK;
    assert!(
        (field[0] - want).abs() < 0.015,
        "field success {}",
        field[0]
    );
    assert!(field[3] > city[3], "more curses at a rune stone");

    // Better skills, better odds.
    let skilled = blind_inscribe_chances(1, 6, 6);
    assert!(skilled.success > blind_chances(1, 1, 1, StationQuality::City).success);
}

#[test]
fn mishaps_and_curses_are_picked_evenly_and_deterministically() {
    assert_eq!(pick_mishap(0.0), ReadMishap::Backfire);
    assert_eq!(pick_mishap(0.5), ReadMishap::Status);
    assert_eq!(pick_mishap(0.99), ReadMishap::Shattered);
    let curses = vec![CURSE_OF_WITHERING, CURSE_OF_FRAILTY];
    // Sorted by id first, so the order the registry lists them in doesn't matter.
    assert_eq!(pick_curse(curses.clone(), 0.0), Some(CURSE_OF_FRAILTY));
    assert_eq!(pick_curse(curses.clone(), 0.99), Some(CURSE_OF_WITHERING));
    assert_eq!(pick_curse(curses, 1.0), Some(CURSE_OF_WITHERING));
    assert_eq!(pick_curse(vec![], 0.3), None);
}

#[test]
fn rune_teacher_fees_scale_with_tier_and_depth() {
    assert_eq!(safe_reading_fee(1, 0), SAFE_READING_BASE_FEE);
    assert!(safe_reading_fee(2, 0) > safe_reading_fee(1, 0));
    assert!(safe_reading_fee(1, 10) > safe_reading_fee(1, 0));
    assert!(curse_removal_fee(1, 5) > safe_reading_fee(1, 5));
}

#[test]
fn every_rune_teaches_a_non_curse_ability_of_its_tier() {
    let app = content();
    let items = app.world().resource::<Registry<ItemDef>>();
    let abilities = app.world().resource::<Registry<AbilityDef>>();
    let mut taught = Vec::new();
    for item in items.iter() {
        if let ItemKind::Rune(rune) = &item.kind {
            let ability = abilities
                .get(rune.ability)
                .expect("rune teaches a real ability");
            assert!(!ability.curse, "{}: runes never teach curses", item.id);
            assert_eq!(
                item.tier, ability.tier,
                "{}: tier matches its ability",
                item.id
            );
            taught.push(ability.id);
        }
    }
    for ability in abilities.iter().filter(|a| !a.curse) {
        assert!(taught.contains(&ability.id), "{} has no rune", ability.id);
    }
    assert!(abilities.iter().any(|a| a.curse), "at least one curse");
}

#[test]
fn withering_drains_but_never_below_the_floor() {
    let app = content();
    let abilities = app.world().resource::<Registry<AbilityDef>>();
    let mut sword = instance(&app, SWORD_ITEM);
    sword.active_inscriptions[0] = Inscription::Cursed(CURSE_OF_WITHERING);
    let equipment = Equipment {
        weapon: Some(sword),
        ..default()
    };
    assert_eq!(withering_curses(&equipment, abilities), 1);
    assert_eq!(withering_curses(&Equipment::default(), abilities), 0);

    let full = Health::new(100.0);
    assert_eq!(withering_drain(&full, 1), WITHERING_DAMAGE);
    let low = Health {
        current: 100.0 * WITHERING_FLOOR + 0.5,
        max: 100.0,
    };
    assert!((withering_drain(&low, 1) - 0.5).abs() < 1e-4);
    let at_floor = Health {
        current: 100.0 * WITHERING_FLOOR,
        max: 100.0,
    };
    assert_eq!(withering_drain(&at_floor, 3), 0.0);
}

// ------------------------------------------------------------------ headless app

/// Every message the runes module answers with, collected each frame.
#[derive(Resource, Default)]
struct Log {
    read: Vec<RuneRead>,
    inscribed: Vec<Inscribed>,
    refused: Vec<RunesRefusal>,
    removed: Vec<CurseRemoved>,
    consumed: Vec<ItemConsumed>,
    xp: Vec<SkillXpGained>,
    statuses: Vec<ApplyStatus>,
    dealt: Vec<DamageDealt>,
}

#[allow(clippy::too_many_arguments)]
fn collect(
    mut log: ResMut<Log>,
    mut read: MessageReader<RuneRead>,
    mut inscribed: MessageReader<Inscribed>,
    mut refused: MessageReader<RunesRefused>,
    mut removed: MessageReader<CurseRemoved>,
    mut consumed: MessageReader<ItemConsumed>,
    mut xp: MessageReader<SkillXpGained>,
) {
    log.read.extend(read.read().copied());
    log.inscribed.extend(inscribed.read().copied());
    log.refused.extend(refused.read().map(|r| r.reason));
    log.removed.extend(removed.read().copied());
    log.consumed.extend(consumed.read().copied());
    log.xp.extend(xp.read().copied());
}

fn collect_fixed(
    mut log: ResMut<Log>,
    mut statuses: MessageReader<ApplyStatus>,
    mut dealt: MessageReader<DamageDealt>,
) {
    log.statuses.extend(statuses.read().copied());
    log.dealt.extend(dealt.read().copied());
}

/// A headless run with core, content, inventory, combat and runes, on a flat floor.
fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            InventoryPlugin,
            CombatPlugin,
            RunesPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / crate::core::GAMEPLAY_HZ,
        )))
        .init_resource::<Log>()
        .add_systems(Update, collect.after(RunesSystems))
        .add_systems(FixedUpdate, collect_fixed.after(RunesSystems))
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

/// A player at the origin with a sword and Steel Plate, `ink` Rune Ink and `runes` in the bag.
fn spawn_player(app: &mut App, ink: u32, runes: &[ItemId]) -> Entity {
    let mut slots = vec![InventorySlot::Stack {
        item: RUNE_INK,
        amount: ink,
    }];
    slots.extend(
        runes
            .iter()
            .map(|&item| InventorySlot::Stack { item, amount: 1 }),
    );
    let (sword, plate) = (instance(app, SWORD_ITEM), instance(app, STEEL_PLATE));
    let mut stats = Stats::new([10; 5]);
    // Strong enough for the Steel Plate, so it stays active.
    stats.trained[Stat::Strength.index()].value = 30;
    let mut skills = Skills::default();
    skills.progress.insert(
        crate::content::skills::HEAVY_ARMOR,
        SkillProgress { level: 5, xp: 0.0 },
    );
    app.world_mut()
        .spawn((
            Player,
            Faction::Player,
            Health::new(100.0),
            stats,
            skills,
            Inventory { slots },
            Equipment {
                weapon: Some(sword),
                armor: Some(plate),
                backpack: None,
            },
            Gold(0),
            Transform::default(),
        ))
        .id()
}

fn spawn_desk(app: &mut App, quality: StationQuality, at: Vec3) -> Entity {
    let station = Station {
        kind: StationKind::RuneDesk,
        quality,
    };
    app.world_mut().spawn(rune_desk_bundle(station, at)).id()
}

fn know(app: &mut App, ability: AbilityId) {
    app.world_mut()
        .resource_mut::<RunState>()
        .known_abilities
        .insert(ability);
}

fn known(app: &App, ability: AbilityId) -> bool {
    app.world()
        .resource::<RunState>()
        .known_abilities
        .contains(&ability)
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(message);
    // One frame to handle it, one for the inventory to remove what was spent.
    app.update();
    app.update();
}

fn count(app: &App, player: Entity, item: ItemId) -> u32 {
    app.world().get::<Inventory>(player).unwrap().count(item)
}

fn slot(app: &App, player: Entity, slot: RuneSlot) -> Inscription {
    inscription_at(app.world().get::<Equipment>(player).unwrap(), slot).unwrap()
}

fn set_level(app: &mut App, player: Entity, skill: crate::core::ids::SkillId, level: u32) {
    app.world_mut()
        .get_mut::<Skills>(player)
        .unwrap()
        .progress
        .insert(skill, SkillProgress { level, xp: 0.0 });
}

#[test]
fn reading_an_easy_rune_teaches_it_and_keeps_the_rune() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[RUNE_POWER_STRIKE]);
    send(
        &mut app,
        ReadRuneIntent {
            reader: player,
            rune: RUNE_POWER_STRIKE,
        },
    );
    assert!(known(&app, POWER_STRIKE));
    assert_eq!(
        count(&app, player, RUNE_POWER_STRIKE),
        1,
        "reading keeps the rune"
    );
    let log = app.world().resource::<Log>();
    assert_eq!(log.read.len(), 1);
    assert_eq!(log.read[0].mishap, None);
    assert!(
        log.xp
            .iter()
            .any(|x| x.skill == RUNE_READING && x.amount > 0.0)
    );

    // Reading it again is pointless and refused.
    send(
        &mut app,
        ReadRuneIntent {
            reader: player,
            rune: RUNE_POWER_STRIKE,
        },
    );
    assert_eq!(
        app.world().resource::<Log>().refused,
        vec![RunesRefusal::AlreadyKnown]
    );
}

/// Tier 2 at Rune Reading 1 is a 50% mishap: over many attempts both outcomes happen, and a
/// mishap never teaches the ability.
#[test]
fn reading_above_your_level_sometimes_goes_wrong() {
    let mut app = test_app();
    let mut learned = 0;
    let mut mishaps = Vec::new();
    for _ in 0..40 {
        app.world_mut()
            .resource_mut::<RunState>()
            .known_abilities
            .clear();
        let player = spawn_player(&mut app, 0, &[RUNE_WHIRLWIND]);
        send(
            &mut app,
            ReadRuneIntent {
                reader: player,
                rune: RUNE_WHIRLWIND,
            },
        );
        let read = *app.world().resource::<Log>().read.last().unwrap();
        match read.mishap {
            None => {
                learned += 1;
                assert!(known(&app, WHIRLWIND));
            }
            Some(mishap) => {
                assert!(!known(&app, WHIRLWIND));
                let kept = count(&app, player, RUNE_WHIRLWIND);
                assert_eq!(kept, u32::from(mishap != ReadMishap::Shattered));
                mishaps.push(mishap);
            }
        }
        app.world_mut().despawn(player);
    }
    assert!(
        learned > 5 && mishaps.len() > 5,
        "{learned} learned, {mishaps:?}"
    );
    for kind in [
        ReadMishap::Backfire,
        ReadMishap::Status,
        ReadMishap::Shattered,
    ] {
        assert!(mishaps.contains(&kind), "never saw {kind:?}");
    }
}

#[test]
fn reading_is_refused_with_a_hostile_near_but_the_teacher_reads_safely_for_a_fee() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[RUNE_WHIRLWIND]);
    app.world_mut().spawn((
        Faction::Hostile,
        Health::new(10.0),
        Transform::from_xyz(2.0, 0.0, 0.0),
    ));
    send(
        &mut app,
        ReadRuneIntent {
            reader: player,
            rune: RUNE_WHIRLWIND,
        },
    );
    assert_eq!(
        app.world().resource::<Log>().refused,
        vec![RunesRefusal::HostileNearby]
    );

    let fee = safe_reading_fee(2, 0);
    let teacher = |app: &mut App| {
        send(
            app,
            SafeReadRequested {
                reader: player,
                rune: RUNE_WHIRLWIND,
                fee,
            },
        )
    };
    teacher(&mut app);
    assert_eq!(
        *app.world().resource::<Log>().refused.last().unwrap(),
        RunesRefusal::NotEnoughGold { needed: fee }
    );
    app.world_mut().get_mut::<Gold>(player).unwrap().0 = fee + 5;
    teacher(&mut app);
    assert!(known(&app, WHIRLWIND), "the teacher never fails");
    assert_eq!(app.world().get::<Gold>(player).unwrap().0, 5);
    assert!(app.world().resource::<Log>().read.last().unwrap().safe);
}

#[test]
fn inscribing_costs_ink_and_respects_slot_rules() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 5, &[]);
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    let inscribe = |ability, slot, overwrite| InscribeIntent {
        inscriber: player,
        station: desk,
        ability,
        slot,
        overwrite,
    };

    // Unknown abilities can't be inscribed.
    send(&mut app, inscribe(POWER_STRIKE, Q, false));
    know(&mut app, POWER_STRIKE);
    know(&mut app, ARCANE_BOLT);
    know(&mut app, STONESKIN);
    // A staff spell doesn't fit the sword; Stoneskin is passive, not for the active E slot.
    send(&mut app, inscribe(ARCANE_BOLT, Q, false));
    send(&mut app, inscribe(STONESKIN, ARMOR_E, false));
    assert_eq!(
        app.world().resource::<Log>().refused,
        vec![
            RunesRefusal::NotKnown,
            RunesRefusal::DoesNotFit,
            RunesRefusal::DoesNotFit
        ]
    );
    assert_eq!(count(&app, player, RUNE_INK), 5, "refusals cost nothing");

    // Tier 1 at Rune Inscribing 1: 2 ink, always succeeds.
    send(&mut app, inscribe(POWER_STRIKE, Q, false));
    assert_eq!(slot(&app, player, Q), Inscription::Ability(POWER_STRIKE));
    assert_eq!(count(&app, player, RUNE_INK), 3);
    assert!(
        app.world()
            .resource::<Log>()
            .xp
            .iter()
            .any(|x| x.skill == RUNE_INSCRIBING)
    );

    // Overwriting needs confirmation.
    know(&mut app, WHIRLWIND);
    set_level(&mut app, player, RUNE_INSCRIBING, 6); // on-level for tier 2: no failure
    send(&mut app, inscribe(WHIRLWIND, Q, false));
    assert_eq!(
        *app.world().resource::<Log>().refused.last().unwrap(),
        RunesRefusal::SlotTaken
    );
    send(&mut app, inscribe(WHIRLWIND, Q, true));
    assert_eq!(slot(&app, player, Q), Inscription::Ability(WHIRLWIND));
    assert_eq!(
        count(&app, player, RUNE_INK),
        0,
        "tier 2 at level 6 = 3 ink"
    );
    assert!(
        known(&app, POWER_STRIKE),
        "you still know what you overwrote"
    );

    // Out of ink.
    send(&mut app, inscribe(STONESKIN, ARMOR_P1, false));
    assert_eq!(
        *app.world().resource::<Log>().refused.last().unwrap(),
        RunesRefusal::NotEnoughInk {
            needed: 1,
            carried: 0
        }
    );
}

#[test]
fn two_inscriptions_in_one_frame_cannot_spend_the_same_ink() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 2, &[]);
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    know(&mut app, POWER_STRIKE);
    know(&mut app, STONESKIN);
    app.world_mut().write_message(InscribeIntent {
        inscriber: player,
        station: desk,
        ability: POWER_STRIKE,
        slot: Q,
        overwrite: false,
    });
    send(
        &mut app,
        InscribeIntent {
            inscriber: player,
            station: desk,
            ability: STONESKIN,
            slot: ARMOR_P1,
            overwrite: false,
        },
    );
    assert_eq!(slot(&app, player, Q), Inscription::Ability(POWER_STRIKE));
    assert_eq!(slot(&app, player, ARMOR_P1), Inscription::Empty);
    assert!(matches!(
        app.world().resource::<Log>().refused[..],
        [RunesRefusal::NotEnoughInk { carried: 0, .. }]
    ));
}

#[test]
fn inscribing_needs_a_rune_desk_in_reach_and_no_hostiles() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 10, &[]);
    let far = spawn_desk(&mut app, StationQuality::City, Vec3::new(9.0, 0.0, 0.0));
    let near = spawn_desk(&mut app, StationQuality::Field, Vec3::new(1.0, 0.0, 0.0));
    know(&mut app, POWER_STRIKE);
    let inscribe = |station| InscribeIntent {
        inscriber: player,
        station,
        ability: POWER_STRIKE,
        slot: Q,
        overwrite: false,
    };
    send(&mut app, inscribe(far));
    let hostile = app
        .world_mut()
        .spawn((
            Faction::Hostile,
            Health::new(10.0),
            Transform::from_xyz(-3.0, 0.0, 0.0),
        ))
        .id();
    send(&mut app, inscribe(near));
    assert_eq!(
        app.world().resource::<Log>().refused,
        vec![RunesRefusal::TooFar, RunesRefusal::HostileNearby]
    );
    app.world_mut().despawn(hostile);
    // A rune stone (field) costs FIELD_EXTRA_INK more.
    send(&mut app, inscribe(near));
    assert_eq!(slot(&app, player, Q), Inscription::Ability(POWER_STRIKE));
    assert_eq!(count(&app, player, RUNE_INK), 10 - 2 - FIELD_EXTRA_INK);
}

/// Blind inscribing always uses up the rune and the ink; over many tries it sometimes succeeds
/// (inscribed *and* learned) and sometimes curses the slot.
#[test]
fn blind_inscribing_can_succeed_or_curse() {
    let mut app = test_app();
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    let mut outcomes = Vec::new();
    for _ in 0..60 {
        app.world_mut()
            .resource_mut::<RunState>()
            .known_abilities
            .clear();
        let player = spawn_player(&mut app, 2, &[RUNE_POWER_STRIKE]);
        send(
            &mut app,
            BlindInscribeIntent {
                inscriber: player,
                station: desk,
                rune: RUNE_POWER_STRIKE,
                slot: Q,
                overwrite: false,
            },
        );
        let inscribed = *app.world().resource::<Log>().inscribed.last().unwrap();
        let outcome = inscribed.blind.unwrap();
        assert_eq!(
            count(&app, player, RUNE_POWER_STRIKE),
            0,
            "the rune is used up"
        );
        assert_eq!(count(&app, player, RUNE_INK), 0, "the ink is spent");
        match outcome {
            BlindOutcome::Success => {
                assert_eq!(slot(&app, player, Q), Inscription::Ability(POWER_STRIKE));
                assert!(known(&app, POWER_STRIKE));
            }
            BlindOutcome::Cursed(curse) => {
                assert_eq!(slot(&app, player, Q), Inscription::Cursed(curse));
                assert!(!known(&app, POWER_STRIKE));
            }
            BlindOutcome::Shattered | BlindOutcome::Backfire => {
                assert_eq!(slot(&app, player, Q), Inscription::Empty);
                assert!(!known(&app, POWER_STRIKE));
            }
        }
        outcomes.push(outcome);
        app.world_mut().despawn(player);
    }
    assert!(outcomes.contains(&BlindOutcome::Success), "{outcomes:?}");
    assert!(
        outcomes
            .iter()
            .any(|o| matches!(o, BlindOutcome::Cursed(_))),
        "{outcomes:?}"
    );
    assert!(outcomes.contains(&BlindOutcome::Backfire), "{outcomes:?}");
}

#[test]
fn blind_inscribing_a_known_rune_is_refused() {
    let mut app = test_app();
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    let player = spawn_player(&mut app, 2, &[RUNE_POWER_STRIKE]);
    know(&mut app, POWER_STRIKE);
    send(
        &mut app,
        BlindInscribeIntent {
            inscriber: player,
            station: desk,
            rune: RUNE_POWER_STRIKE,
            slot: Q,
            overwrite: false,
        },
    );
    assert_eq!(
        app.world().resource::<Log>().refused,
        vec![RunesRefusal::NotUnread]
    );
}

#[test]
fn cursed_slots_block_inscribing_until_the_teacher_lifts_them() {
    let mut app = test_app();
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    let player = spawn_player(&mut app, 4, &[]);
    know(&mut app, POWER_STRIKE);
    {
        let mut equipment = app.world_mut().get_mut::<Equipment>(player).unwrap();
        equipment.weapon.as_mut().unwrap().active_inscriptions[0] =
            Inscription::Cursed(CURSE_OF_FRAILTY);
    }
    let inscribe = InscribeIntent {
        inscriber: player,
        station: desk,
        ability: POWER_STRIKE,
        slot: Q,
        overwrite: true,
    };
    send(&mut app, inscribe);
    let fee = curse_removal_fee(1, 0);
    app.world_mut().get_mut::<Gold>(player).unwrap().0 = fee;
    // An empty slot isn't cursed: refused and free.
    send(
        &mut app,
        RemoveCurseRequested {
            entity: player,
            slot: ARMOR_P1,
            fee,
        },
    );
    send(
        &mut app,
        RemoveCurseRequested {
            entity: player,
            slot: Q,
            fee,
        },
    );
    let log = app.world().resource::<Log>();
    assert_eq!(
        log.refused,
        vec![RunesRefusal::SlotCursed, RunesRefusal::NotCursed]
    );
    assert_eq!(log.removed.len(), 1);
    assert_eq!(slot(&app, player, Q), Inscription::Empty);
    assert_eq!(app.world().get::<Gold>(player).unwrap().0, 0);
    send(&mut app, inscribe);
    assert_eq!(slot(&app, player, Q), Inscription::Ability(POWER_STRIKE));
}

/// Learned from anywhere (an NPC, a scroll): recorded in the run's known abilities.
#[test]
fn ability_learned_from_anyone_is_recorded() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[]);
    send(
        &mut app,
        AbilityLearned {
            entity: player,
            ability: FROST_NOVA,
        },
    );
    assert!(known(&app, FROST_NOVA));
}

/// An inscribed Whirlwind cast with Q hits every hostile around, not the ones further away.
#[test]
fn whirlwind_hits_everything_around_the_caster() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[]);
    {
        let mut entity = app.world_mut().entity_mut(player);
        let mut equipment = entity.get_mut::<Equipment>().unwrap();
        equipment.weapon.as_mut().unwrap().active_inscriptions[0] = Inscription::Ability(WHIRLWIND);
        let mut stats = entity.get_mut::<Stats>().unwrap();
        stats.trained[Stat::Strength.index()].value = 30;
        let mut skills = entity.get_mut::<Skills>().unwrap();
        skills.progress.insert(
            crate::content::skills::SWORD,
            SkillProgress { level: 3, xp: 0.0 },
        );
    }
    let mut hostile = |at: Vec3| {
        app.world_mut()
            .spawn((
                Faction::Hostile,
                Health::new(500.0),
                Transform::from_translation(at),
            ))
            .id()
    };
    let behind = hostile(Vec3::new(0.0, 0.0, -1.5));
    let front = hostile(Vec3::new(1.5, 0.0, 0.0));
    let far = hostile(Vec3::new(6.0, 0.0, 0.0));
    // Inventory keeps `ActiveGear`/`Weapon` in sync; give it a frame.
    app.update();
    assert!(app.world().get::<Weapon>(player).is_some());
    assert_eq!(
        app.world().get::<ActiveGear>(player).map(|g| g.weapon),
        Some(true)
    );
    app.world_mut().write_message(UseAbilityIntent {
        caster: player,
        slot: AbilitySlot::Weapon(0),
        target: Vec3::X,
    });
    for _ in 0..40 {
        app.update();
    }
    let log = app.world().resource::<Log>();
    let hit = |e| {
        log.dealt
            .iter()
            .any(|d| d.target == e && d.source == Some(player))
    };
    assert!(hit(behind) && hit(front), "everything around is hit");
    assert!(!hit(far), "out of reach");
}

/// Frost Nova freezes nearby enemies; Battle Cry strengthens the caster.
#[test]
fn frost_nova_freezes_and_battle_cry_strengthens() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[]);
    {
        let staff = instance(&app, STAFF_ITEM);
        let mut entity = app.world_mut().entity_mut(player);
        let mut equipment = entity.get_mut::<Equipment>().unwrap();
        let mut staff = staff;
        staff.active_inscriptions[0] = Inscription::Ability(FROST_NOVA);
        equipment.weapon = Some(staff);
        equipment.armor.as_mut().unwrap().active_inscriptions[0] = Inscription::Ability(BATTLE_CRY);
        let mut stats = entity.get_mut::<Stats>().unwrap();
        stats.trained[Stat::Magic.index()].value = 30;
        stats.trained[Stat::Toughness.index()].value = 30;
        let mut skills = entity.get_mut::<Skills>().unwrap();
        skills.progress.insert(
            crate::content::skills::STAFF,
            SkillProgress { level: 3, xp: 0.0 },
        );
    }
    let enemy = app
        .world_mut()
        .spawn((
            Faction::Hostile,
            Health::new(500.0),
            Transform::from_xyz(2.0, 0.0, 0.0),
        ))
        .id();
    app.update();
    for slot in [AbilitySlot::Weapon(0), AbilitySlot::Armor(0)] {
        app.world_mut().write_message(UseAbilityIntent {
            caster: player,
            slot,
            target: Vec3::X,
        });
        for _ in 0..30 {
            app.update();
        }
    }
    let log = app.world().resource::<Log>();
    assert!(
        log.statuses
            .iter()
            .any(|s| s.target == enemy && s.status == crate::content::statuses::FROZEN)
    );
    assert!(
        log.statuses
            .iter()
            .any(|s| s.target == player && s.status == crate::content::statuses::STRENGTHENED)
    );
    assert!(log.dealt.iter().any(|d| d.target == enemy));
}

/// The Curse of Withering drains a cursed player in fixed time, down to its floor.
#[test]
fn curse_of_withering_drains_health() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[]);
    app.world_mut()
        .get_mut::<Equipment>(player)
        .unwrap()
        .weapon
        .as_mut()
        .unwrap()
        .active_inscriptions[0] = Inscription::Cursed(CURSE_OF_WITHERING);
    let ticks = (WITHERING_INTERVAL * 2.5 * crate::core::GAMEPLAY_HZ as f32) as usize;
    for _ in 0..ticks {
        app.update();
    }
    let health = app.world().get::<Health>(player).unwrap().current;
    assert!(
        (health - (100.0 - 2.0 * WITHERING_DAMAGE)).abs() < 0.01,
        "two pulses: {health}"
    );
}

/// The window opens on interaction with a desk in reach (and not with a hostile near).
#[test]
fn interacting_with_a_desk_opens_its_window() {
    let mut app = test_app();
    let player = spawn_player(&mut app, 0, &[RUNE_POWER_STRIKE]);
    let desk = spawn_desk(&mut app, StationQuality::City, Vec3::new(1.0, 0.0, 0.0));
    assert!(app.world().get::<Interactable>(desk).is_some());
    send(
        &mut app,
        crate::core::messages::InteractIntent {
            actor: player,
            target: Some(desk),
        },
    );
    let mut windows = app.world_mut().query::<&RuneDeskWindow>();
    let open: Vec<_> = windows.iter(app.world()).collect();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].player, open[0].station), (player, desk));
    assert_eq!(open[0].quality, StationQuality::City);
    // The player's window: in co-op only their device drives it.
    let owners: Vec<Entity> = app
        .world_mut()
        .query_filtered::<&crate::core::party::WindowOwner, With<RuneDeskWindow>>()
        .iter(app.world())
        .map(|owner| owner.0)
        .collect();
    assert_eq!(owners, vec![player]);
}
