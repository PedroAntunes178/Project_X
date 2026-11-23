//! The crafting rules as pure functions: no ECS access, no randomness of their own, no side
//! effects. Systems gather the inputs (inventory, skill level, a random roll) and send the
//! messages; everything that decides *what happens* lives here, so it is easy to unit test.

use bevy::prelude::*;

use super::api::{CraftOutcome, CraftRefusal, RecipeDef};
use crate::core::components::Station;
use crate::core::difficulty::{FIELD_STATION_XP_MULTIPLIER, xp_scale};
use crate::core::grid::{POINT_SPACING, StationKind, StationQuality};
use crate::core::items::Inventory;
use crate::core::registry::Registry;
use crate::progression::api::{brew_failure_chance, tier_level};

/// How close (meters, on the ground plane) the player walks before using a station
/// (`Interactable::radius`).
pub const STATION_REACH: f32 = 1.8;

/// Extra distance accepted on top of a station's reach: the player module sends the
/// `InteractIntent` up to one point spacing further away when its walk ends short (the station
/// stands where nobody can walk), plus a little for rounding.
pub const REACH_SLACK: f32 = POINT_SPACING + 0.25;

/// A failed brew still teaches something: this fraction of the XP.
pub const FAILED_BREW_XP_MULTIPLIER: f32 = 0.5;

/// What the window says when a brew fails.
pub const BREW_FAILED_MESSAGE: &str = "The brew turns murky... you made a Spoiled Brew.";

/// The name shown on a station's window: "Cauldron", "Abandoned Cauldron", "Campfire"...
pub fn station_name(station: Station) -> &'static str {
    match (station.kind, station.quality) {
        (StationKind::Cauldron, StationQuality::City) => "Cauldron",
        (StationKind::Cauldron, StationQuality::Field) => "Abandoned Cauldron",
        (StationKind::Campfire, _) => "Campfire",
        (StationKind::RuneDesk, StationQuality::City) => "Rune Desk",
        (StationKind::RuneDesk, StationQuality::Field) => "Ancient Rune Stone",
    }
}

/// Every recipe made at a station of `kind`, in registration order (so the window's list
/// never shuffles).
pub fn recipes_at(
    kind: StationKind,
    recipes: &Registry<RecipeDef>,
) -> impl Iterator<Item = &RecipeDef> {
    recipes.iter().filter(move |r| r.station == kind)
}

/// Whether `recipe` can be crafted right now at a station of kind `station`, by someone with
/// `inventory` and `skill_level` in the recipe's skill.
///
/// Checks, in this order: the station kind, the skill level, then the ingredients. The first
/// problem found is returned, which is also the one the window shows.
pub fn can_craft(
    recipe: &RecipeDef,
    inventory: &Inventory,
    skill_level: u32,
    station: StationKind,
) -> Result<(), CraftRefusal> {
    if recipe.station != station {
        return Err(CraftRefusal::WrongStation);
    }
    if skill_level < recipe.min_level {
        return Err(CraftRefusal::SkillTooLow {
            needed: recipe.min_level,
        });
    }
    let has_everything = recipe
        .inputs
        .iter()
        .all(|&(item, amount)| inventory.has(item, amount));
    if !has_everything {
        return Err(CraftRefusal::MissingIngredients);
    }
    Ok(())
}

/// Chance (0..1) that crafting `recipe` with `skill_level` fails. Recipes without
/// `fails_into` (cooking) never fail; brews use `progression::api::brew_failure_chance`.
pub fn failure_chance(recipe: &RecipeDef, skill_level: u32) -> f32 {
    match recipe.fails_into {
        Some(_) => brew_failure_chance(skill_level, recipe.tier),
        None => 0.0,
    }
}

/// XP multiplier of a station: an abandoned (field) cauldron teaches only
/// `FIELD_STATION_XP_MULTIPLIER` as much. Campfires are the same everywhere.
pub fn station_xp_multiplier(station: Station) -> f32 {
    match (station.kind, station.quality) {
        (StationKind::Cauldron | StationKind::RuneDesk, StationQuality::Field) => {
            FIELD_STATION_XP_MULTIPLIER
        }
        _ => 1.0,
    }
}

/// Skill XP for one craft of `recipe` with `skill_level` at `station`.
///
/// `recipe.xp`, scaled by `difficulty::xp_scale` (the recipe counts as a source of level
/// `tier_level(tier)`: outgrown recipes teach little, harder ones more), by the station
/// (`station_xp_multiplier`) and by `FAILED_BREW_XP_MULTIPLIER` if the brew failed.
pub fn craft_xp(recipe: &RecipeDef, skill_level: u32, station: Station, failed: bool) -> f32 {
    let failed_multiplier = if failed {
        FAILED_BREW_XP_MULTIPLIER
    } else {
        1.0
    };
    recipe.xp
        * xp_scale(tier_level(recipe.tier), skill_level)
        * station_xp_multiplier(station)
        * failed_multiplier
}

/// Crafts `recipe` (call `can_craft` first): what comes out and the XP it gives.
///
/// `roll` is a random number in `0.0..1.0` from the caller's `RunRng` stream, which keeps this
/// function pure: the brew fails when `roll < failure_chance`. A failed brew makes one
/// `fails_into` item (a Spoiled Brew), whatever the recipe's amount.
pub fn craft(recipe: &RecipeDef, skill_level: u32, station: Station, roll: f32) -> CraftOutcome {
    let failed = roll < failure_chance(recipe, skill_level);
    let (output, amount) = match recipe.fails_into {
        Some(spoiled) if failed => (spoiled, 1),
        _ => (recipe.output, recipe.amount),
    };
    CraftOutcome {
        output,
        amount,
        failed,
        xp: craft_xp(recipe, skill_level, station, failed),
    }
}

/// Whether any of `hostiles` (positions of living hostile creatures) is within `radius` of
/// `position`, on the ground plane. Stations can't be used then (`STATION_HOSTILE_RADIUS`).
pub fn hostile_within(
    position: Vec3,
    hostiles: impl IntoIterator<Item = Vec3>,
    radius: f32,
) -> bool {
    hostiles
        .into_iter()
        .any(|hostile| position.xz().distance(hostile.xz()) <= radius)
}

/// Whether something at `actor` can use a station at `station` with reach `radius`
/// (ground-plane distance, plus `REACH_SLACK`).
pub fn in_reach(actor: Vec3, station: Vec3, radius: f32) -> bool {
    actor.xz().distance(station.xz()) <= radius + REACH_SLACK
}

/// The words the player sees for a refusal.
pub fn refusal_text(reason: CraftRefusal) -> String {
    match reason {
        CraftRefusal::EnemiesNear => "You can't do that with enemies near".into(),
        CraftRefusal::TooFar => "You are too far away".into(),
        CraftRefusal::UnknownRecipe => "You don't know that recipe".into(),
        CraftRefusal::WrongStation => "That isn't made here".into(),
        CraftRefusal::SkillTooLow { needed } => format!("Needs skill level {needed}"),
        CraftRefusal::MissingIngredients => "Missing ingredients".into(),
    }
}
