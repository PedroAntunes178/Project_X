//! Tests for crafting: the pure rules first, then crafting in a headless app (no window).

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use super::api::*;
use super::craft::CraftingRng;
use super::recipes::{
    FIRE_POTION_RECIPE, HEALING_POTION_RECIPE, HEARTY_STEW_RECIPE, RECIPES, RUNE_INK_RECIPE,
    SUNBERRY_TART_RECIPE, validate_recipes,
};
use super::rules::in_reach;
use super::stations::nearest_interactable;
use super::{CraftingPlugin, CraftingStation, CraftingWindow};
use crate::content::BaseContentPlugin;
use crate::content::food::SUNBERRY_TART;
use crate::content::gatherables::{MOSS_HERB, PALE_CAP, RUINSHADE, SUNBERRY};
use crate::content::items::{HEALING_POTION, RUNE_INK, SPOILED_BREW};
use crate::content::skills::{COOKING, POTION_MAKING};
use crate::core::CorePlugin;
use crate::core::components::{
    Faction, Health, Interactable, ModalWindow, Player, STATION_HOSTILE_RADIUS, Station,
};
use crate::core::difficulty::FIELD_STATION_XP_MULTIPLIER;
use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, StationKind, StationQuality};
use crate::core::ids::ItemId;
use crate::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemDef};
use crate::core::messages::{
    FloorGenerated, InteractIntent, ItemConsumed, ItemGained, SkillXpGained,
};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::skills::{SkillDef, Skills};
use crate::core::states::AppState;
use crate::core::stats::Stats;
use crate::effects::api::PotionIdentified;
use crate::inventory::InventoryPlugin;
use crate::progression::api::brew_failure_chance;

const CITY_CAULDRON: Station = Station {
    kind: StationKind::Cauldron,
    quality: StationQuality::City,
};
const FIELD_CAULDRON: Station = Station {
    kind: StationKind::Cauldron,
    quality: StationQuality::Field,
};
const CAMPFIRE: Station = Station {
    kind: StationKind::Campfire,
    quality: StationQuality::Field,
};

fn recipe(id: RecipeId) -> RecipeDef {
    RECIPES.into_iter().find(|r| r.id == id).unwrap()
}

fn bag(items: &[(ItemId, u32)]) -> Inventory {
    Inventory {
        slots: items
            .iter()
            .map(|&(item, amount)| InventorySlot::Stack { item, amount })
            .collect(),
    }
}

// ---------------------------------------------------------------- pure rules

#[test]
fn can_craft_checks_station_skill_and_ingredients() {
    let healing = recipe(HEALING_POTION_RECIPE);
    let enough = bag(&[(MOSS_HERB, 2), (SUNBERRY, 1)]);
    assert_eq!(
        can_craft(&healing, &enough, 1, StationKind::Cauldron),
        Ok(())
    );
    assert_eq!(
        can_craft(&healing, &enough, 1, StationKind::Campfire),
        Err(CraftRefusal::WrongStation)
    );
    let short = bag(&[(MOSS_HERB, 1), (SUNBERRY, 5)]);
    assert_eq!(
        can_craft(&healing, &short, 1, StationKind::Cauldron),
        Err(CraftRefusal::MissingIngredients)
    );

    let fire = recipe(FIRE_POTION_RECIPE);
    let plenty = bag(&[(RUINSHADE, 9), (SUNBERRY, 9)]);
    assert_eq!(
        can_craft(&fire, &plenty, 2, StationKind::Cauldron),
        Err(CraftRefusal::SkillTooLow {
            needed: fire.min_level
        })
    );
    assert_eq!(
        can_craft(&fire, &plenty, fire.min_level, StationKind::Cauldron),
        Ok(())
    );
}

#[test]
fn brews_fail_below_the_failure_chance_into_one_spoiled_brew() {
    let ink = recipe(RUNE_INK_RECIPE);
    let chance = failure_chance(&ink, 1);
    assert_eq!(chance, brew_failure_chance(1, ink.tier));
    assert!(chance > 0.0);

    let failed = craft(&ink, 1, CITY_CAULDRON, chance - 0.01);
    assert!(failed.failed);
    assert_eq!((failed.output, failed.amount), (SPOILED_BREW, 1));

    let ok = craft(&ink, 1, CITY_CAULDRON, chance + 0.01);
    assert!(!ok.failed);
    assert_eq!((ok.output, ok.amount), (RUNE_INK, 2));
}

#[test]
fn cooking_never_fails() {
    let tart = recipe(SUNBERRY_TART_RECIPE);
    assert_eq!(failure_chance(&tart, 1), 0.0);
    let outcome = craft(&tart, 1, CAMPFIRE, 0.0);
    assert!(!outcome.failed);
    assert_eq!((outcome.output, outcome.amount), (SUNBERRY_TART, 1));
}

#[test]
fn skill_lowers_the_failure_chance() {
    let fire = recipe(FIRE_POTION_RECIPE);
    let novice = failure_chance(&fire, fire.min_level);
    let expert = failure_chance(&fire, 11);
    assert!(novice > 0.3, "tier 2 at level 3 is risky: {novice}");
    // 0.15 − 5 × 0.03 isn't exactly 0 in floating point.
    assert!(expert < 1e-6, "five levels above: no risk ({expert})");
}

#[test]
fn xp_follows_station_failure_and_skill() {
    let healing = recipe(HEALING_POTION_RECIPE);
    let base = craft_xp(&healing, 1, CITY_CAULDRON, false);
    assert_eq!(
        base, healing.xp,
        "on-level at a city cauldron: the recipe's XP"
    );
    assert_eq!(
        craft_xp(&healing, 1, FIELD_CAULDRON, false),
        base * FIELD_STATION_XP_MULTIPLIER
    );
    assert_eq!(
        craft_xp(&healing, 1, CITY_CAULDRON, true),
        base * FAILED_BREW_XP_MULTIPLIER
    );
    assert!(
        craft_xp(&healing, 8, CITY_CAULDRON, false) < base,
        "outgrown"
    );
    assert!(craft_xp(&healing, 99, CITY_CAULDRON, false) > 0.0);
    // Campfires are campfires everywhere: no field penalty.
    let tart = recipe(SUNBERRY_TART_RECIPE);
    assert_eq!(craft_xp(&tart, 1, CAMPFIRE, false), tart.xp);
}

#[test]
fn hostiles_block_stations_only_when_close() {
    let near = Vec3::new(STATION_HOSTILE_RADIUS - 0.5, 3.0, 0.0);
    let far = Vec3::new(STATION_HOSTILE_RADIUS + 0.5, 0.0, 0.0);
    assert!(hostile_within(
        Vec3::ZERO,
        [far, near],
        STATION_HOSTILE_RADIUS
    ));
    assert!(!hostile_within(Vec3::ZERO, [far], STATION_HOSTILE_RADIUS));
    assert!(!hostile_within(Vec3::ZERO, [], STATION_HOSTILE_RADIUS));
}

#[test]
fn reach_and_nearest_station() {
    assert!(in_reach(
        Vec3::ZERO,
        Vec3::new(1.5, 2.0, 0.0),
        STATION_REACH
    ));
    assert!(!in_reach(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        STATION_REACH
    ));
    let [a, b] = [1, 2].map(|i| Entity::from_raw_u32(i).unwrap());
    let candidates = [(a, Vec3::X, 1.8), (b, Vec3::X * 0.5, 1.8)];
    assert_eq!(nearest_interactable(Vec3::ZERO, candidates), Some(b));
}

#[test]
fn every_recipe_is_valid_and_stations_list_theirs() {
    let mut app = App::new();
    app.add_plugins((StatesPlugin, CorePlugin, BaseContentPlugin));
    super::recipes::register(&mut app);
    let world = app.world();
    let recipes = world.resource::<Registry<RecipeDef>>();
    let errors = validate_recipes(
        recipes,
        world.resource::<Registry<ItemDef>>(),
        world.resource::<Registry<SkillDef>>(),
    );
    assert!(errors.is_empty(), "recipe errors:\n{}", errors.join("\n"));

    let potions = recipes_at(StationKind::Cauldron, recipes).count();
    let foods = recipes_at(StationKind::Campfire, recipes).count();
    assert!(potions >= 3, "M1: 2-3 potions plus Rune Ink");
    assert!(foods >= 2, "M1: 2 food recipes");
    assert!(recipes.iter().any(|r| r.output == RUNE_INK));
    for recipe in recipes.iter() {
        let skill = match recipe.station {
            StationKind::Cauldron => POTION_MAKING,
            _ => COOKING,
        };
        assert_eq!(recipe.skill, skill, "{}", recipe.id);
        assert_eq!(
            recipe.fails_into.is_some(),
            recipe.station == StationKind::Cauldron,
            "{}: brews fail, cooking doesn't",
            recipe.id
        );
    }
}

#[test]
fn the_brewing_stream_is_seeded_and_fair() {
    let rolls = |seed| {
        let mut rng = CraftingRng::default();
        (0..1000)
            .map(|_| rng.roll(RunRng::new(seed)))
            .collect::<Vec<f32>>()
    };
    let a = rolls(42);
    assert_eq!(a, rolls(42), "same seed, same brews");
    assert_ne!(a, rolls(43));
    assert!(a.iter().all(|r| (0.0..1.0).contains(r)));
    assert_ne!(a[0], a[1], "each brew gets its own roll");

    // With a fixed seed, about 15% of on-level brews fail.
    let chance = brew_failure_chance(1, 1);
    let failures = a.iter().filter(|&&roll| roll < chance).count();
    assert!((100..=200).contains(&failures), "{failures} of 1000");

    // A new run (new seed) restarts the stream from that seed.
    let mut rng = CraftingRng::default();
    rng.roll(RunRng::new(1));
    assert_eq!(rng.roll(RunRng::new(42)), a[0]);
}

// ---------------------------------------------------------------- headless app

/// Core, content, inventory and crafting in a run, without a window.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            InventoryPlugin,
            CraftingPlugin,
        ))
        .insert_state(AppState::InRun)
        // Each update advances time by more than one fixed step, so the fixed step runs every
        // frame and Bevy clears old messages every frame (see `messages`).
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )));
    app.update(); // Startup: core rolls the run (RunState, RunRng)
    app.insert_resource(RunRng::new(7));
    app
}

fn spawn_player(app: &mut App, items: &[(ItemId, u32)], skills: Skills) -> Entity {
    let player = app
        .world_mut()
        .spawn((
            Player,
            Transform::default(),
            bag(items),
            Equipment::default(),
            Gold::default(),
            // Strength 10: enough carrying capacity for the ingredients and what they make.
            Stats::new([10; 5]),
            skills,
        ))
        .id();
    // Let the inventory module add its own components (quick slots, carry load...).
    app.update();
    player
}

fn spawn_station(app: &mut App, station: Station, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((
            CraftingStation,
            station,
            Interactable {
                radius: STATION_REACH,
            },
            Transform::from_translation(at),
        ))
        .id()
}

fn messages<M: Message + Clone>(app: &App) -> Vec<M> {
    app.world()
        .resource::<Messages<M>>()
        .iter_current_update_messages()
        .cloned()
        .collect()
}

fn request(app: &mut App, crafter: Entity, station: Entity, recipe: RecipeId) {
    app.world_mut().write_message(CraftRequested {
        crafter,
        station,
        recipe,
    });
    app.update();
}

fn count(app: &App, player: Entity, item: ItemId) -> u32 {
    app.world().get::<Inventory>(player).unwrap().count(item)
}

#[test]
fn cooking_uses_ingredients_gives_food_and_cooking_xp() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(SUNBERRY, 7)], Skills::default());
    let fire = spawn_station(&mut app, CAMPFIRE, Vec3::X);
    request(&mut app, player, fire, SUNBERRY_TART_RECIPE);

    assert_eq!(count(&app, player, SUNBERRY), 4);
    assert_eq!(count(&app, player, SUNBERRY_TART), 1);
    let consumed = messages::<ItemConsumed>(&app);
    assert_eq!(consumed.len(), 3, "one ItemConsumed per item used");
    let xp = messages::<SkillXpGained>(&app);
    assert_eq!(xp.len(), 1);
    assert_eq!(xp[0].skill, COOKING);
    assert_eq!(xp[0].amount, recipe(SUNBERRY_TART_RECIPE).xp);
    assert_eq!(xp[0].source, Some(fire));
    assert!(
        messages::<PotionIdentified>(&app).is_empty(),
        "food isn't a potion"
    );
}

#[test]
fn brewing_identifies_what_comes_out() {
    let mut app = app();
    // Expert brewer: tier 1 never fails at level 6+.
    let mut skills = Skills::default();
    skills.get_mut(POTION_MAKING).level = 10;
    let player = spawn_player(&mut app, &[(MOSS_HERB, 4), (SUNBERRY, 2)], skills);
    let cauldron = spawn_station(&mut app, CITY_CAULDRON, Vec3::X);
    request(&mut app, player, cauldron, HEALING_POTION_RECIPE);

    assert_eq!(count(&app, player, HEALING_POTION), 1);
    assert_eq!(count(&app, player, MOSS_HERB), 2);
    let identified = messages::<PotionIdentified>(&app);
    assert_eq!(identified.len(), 1);
    assert_eq!(identified[0].potion, HEALING_POTION);
    let crafted = messages::<Crafted>(&app);
    assert_eq!(crafted.len(), 1);
    assert!(!crafted[0].failed);
    assert_eq!(messages::<SkillXpGained>(&app)[0].skill, POTION_MAKING);
}

#[test]
fn failed_brews_use_ingredients_and_give_an_identified_spoiled_brew() {
    let mut app = app();
    // A tier-2 recipe at the minimum level fails often; brew until one fails.
    let mut skills = Skills::default();
    skills.get_mut(POTION_MAKING).level = 3;
    let player = spawn_player(&mut app, &[(RUINSHADE, 40), (SUNBERRY, 20)], skills);
    let cauldron = spawn_station(&mut app, FIELD_CAULDRON, Vec3::X);
    let fire = recipe(FIRE_POTION_RECIPE);
    let mut brews = 0;
    let failure = loop {
        request(&mut app, player, cauldron, FIRE_POTION_RECIPE);
        brews += 1;
        let crafted = messages::<Crafted>(&app);
        assert_eq!(crafted.len(), 1);
        if crafted[0].failed {
            break crafted[0];
        }
        assert!(
            brews < 20,
            "a {}% brew never failed",
            failure_chance(&fire, 3) * 100.0
        );
    };
    assert_eq!((failure.output, failure.amount), (SPOILED_BREW, 1));
    assert_eq!(count(&app, player, RUINSHADE), 40 - 2 * brews);
    assert_eq!(count(&app, player, SPOILED_BREW), 1);
    let identified = messages::<PotionIdentified>(&app);
    assert_eq!(identified[0].potion, SPOILED_BREW, "you know what you made");
    let xp = messages::<SkillXpGained>(&app)[0].amount;
    assert_eq!(xp, craft_xp(&fire, 3, FIELD_CAULDRON, true));
}

#[test]
fn the_same_seed_brews_the_same_way() {
    let outcomes = || {
        let mut app = app();
        let mut skills = Skills::default();
        skills.get_mut(POTION_MAKING).level = 3;
        let player = spawn_player(&mut app, &[(RUINSHADE, 20), (SUNBERRY, 10)], skills);
        let cauldron = spawn_station(&mut app, CITY_CAULDRON, Vec3::X);
        (0..10)
            .map(|_| {
                request(&mut app, player, cauldron, FIRE_POTION_RECIPE);
                messages::<Crafted>(&app)[0].failed
            })
            .collect::<Vec<bool>>()
    };
    let first = outcomes();
    assert_eq!(first, outcomes());
    assert!(first.contains(&true) && first.contains(&false), "{first:?}");
}

#[test]
fn refusals_leave_the_bag_alone() {
    let mut app = app();
    let player = spawn_player(
        &mut app,
        &[(MOSS_HERB, 1), (SUNBERRY, 1)],
        Skills::default(),
    );
    let cauldron = spawn_station(&mut app, CITY_CAULDRON, Vec3::X);
    let far_fire = spawn_station(&mut app, CAMPFIRE, Vec3::new(30.0, 0.0, 0.0));

    let cases = [
        (
            cauldron,
            HEALING_POTION_RECIPE,
            CraftRefusal::MissingIngredients,
        ),
        (cauldron, SUNBERRY_TART_RECIPE, CraftRefusal::WrongStation),
        (
            cauldron,
            FIRE_POTION_RECIPE,
            CraftRefusal::SkillTooLow { needed: 3 },
        ),
        (far_fire, HEARTY_STEW_RECIPE, CraftRefusal::TooFar),
        (cauldron, RecipeId("nope"), CraftRefusal::UnknownRecipe),
    ];
    for (station, recipe, reason) in cases {
        request(&mut app, player, station, recipe);
        let refused = messages::<CraftRefused>(&app);
        assert_eq!(refused.len(), 1, "{recipe}");
        assert_eq!(refused[0].reason, reason, "{recipe}");
        assert!(messages::<ItemGained>(&app).is_empty());
        assert!(messages::<ItemConsumed>(&app).is_empty());
    }
    assert_eq!(count(&app, player, MOSS_HERB), 1);
}

#[test]
fn two_crafts_in_one_frame_only_use_what_is_there() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(SUNBERRY, 4)], Skills::default());
    let fire = spawn_station(&mut app, CAMPFIRE, Vec3::X);
    for _ in 0..2 {
        app.world_mut().write_message(CraftRequested {
            crafter: player,
            station: fire,
            recipe: SUNBERRY_TART_RECIPE,
        });
    }
    app.update();
    assert_eq!(count(&app, player, SUNBERRY_TART), 1);
    assert_eq!(count(&app, player, SUNBERRY), 1);
    assert_eq!(messages::<CraftRefused>(&app).len(), 1);
}

#[test]
fn interacting_opens_a_modal_window_unless_enemies_are_near() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(PALE_CAP, 1)], Skills::default());
    let cauldron = spawn_station(&mut app, CITY_CAULDRON, Vec3::X);
    let interact = |app: &mut App| {
        app.world_mut().write_message(InteractIntent {
            actor: player,
            target: Some(cauldron),
        });
        app.update();
    };
    let windows = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&CraftingWindow, With<ModalWindow>>()
            .iter(app.world())
            .count()
    };

    // A hostile wolf nearby: refused.
    let wolf = app
        .world_mut()
        .spawn((
            Faction::Hostile,
            Health::new(10.0),
            Transform::from_xyz(3.0, 0.0, 0.0),
        ))
        .id();
    interact(&mut app);
    assert_eq!(windows(&mut app), 0);
    let refused = messages::<CraftRefused>(&app);
    assert_eq!(refused[0].reason, CraftRefusal::EnemiesNear);
    assert_eq!(
        refusal_text(refused[0].reason),
        "You can't do that with enemies near"
    );

    // The wolf is gone: the window opens (once, however often you click).
    app.world_mut().despawn(wolf);
    interact(&mut app);
    interact(&mut app);
    assert_eq!(windows(&mut app), 1);
    // The crafter's window: in co-op only their device drives it.
    let owners: Vec<Entity> = app
        .world_mut()
        .query_filtered::<&crate::core::party::WindowOwner, With<CraftingWindow>>()
        .iter(app.world())
        .map(|owner| owner.0)
        .collect();
    assert_eq!(owners, vec![player]);
}

#[test]
fn stations_spawn_from_the_floor_and_are_replaced_on_a_new_floor() {
    let mut app = app();
    let mut grid = FloorGrid::lattice(1, 6, 6);
    let point = |i: u32| PointId(i);
    grid.spawns = vec![
        Spawn {
            point: point(7),
            kind: SpawnKind::Station {
                kind: StationKind::Cauldron,
                quality: StationQuality::Field,
            },
        },
        Spawn {
            point: point(14),
            kind: SpawnKind::Station {
                kind: StationKind::Campfire,
                quality: StationQuality::Field,
            },
        },
        // The runes module's.
        Spawn {
            point: point(21),
            kind: SpawnKind::Station {
                kind: StationKind::RuneDesk,
                quality: StationQuality::City,
            },
        },
    ];
    grid.finish();
    app.insert_resource(grid);
    for _ in 0..2 {
        app.world_mut().write_message(FloorGenerated { depth: 1 });
        app.update();
        let mut stations = app
            .world_mut()
            .query_filtered::<&Station, With<CraftingStation>>();
        let kinds: Vec<_> = stations.iter(app.world()).map(|s| s.kind).collect();
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        assert!(kinds.contains(&StationKind::Cauldron));
        assert!(kinds.contains(&StationKind::Campfire));
    }
}
