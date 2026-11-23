//! The base game's recipes (M1): three potions and Rune Ink at the cauldron, two foods at the
//! campfire. Ingredients are the plants from `content::gatherables` (foraging).
//!
//! Where the ingredients grow:
//! - Verdant Ruins: Moss Herb, Sunberry (from floor 1), Ruinshade (from floor 3).
//! - Frost Caverns (from floor 3): Frost Berry, Pale Cap.
//!
//! So a Healing Potion and a Sunberry Tart can be made from the very first floor, while
//! Freezing Potions, Fire Potions, Rune Ink and Hearty Stew need a few floors more.

use bevy::prelude::*;

use super::api::{RecipeDef, RecipeId};
use crate::content::food::{HEARTY_STEW, SUNBERRY_TART};
use crate::content::gatherables::{FROST_BERRY, MOSS_HERB, PALE_CAP, RUINSHADE, SUNBERRY};
use crate::content::items::{FIRE_POTION, FREEZING_POTION, HEALING_POTION, RUNE_INK, SPOILED_BREW};
use crate::content::skills::{COOKING, POTION_MAKING};
use crate::core::grid::StationKind;
use crate::core::ids::ItemId;
use crate::core::items::ItemDef;
use crate::core::registry::{RegisterContent, Registry};
use crate::core::skills::SkillDef;

pub const HEALING_POTION_RECIPE: RecipeId = RecipeId("healing_potion");
pub const FREEZING_POTION_RECIPE: RecipeId = RecipeId("freezing_potion");
pub const FIRE_POTION_RECIPE: RecipeId = RecipeId("fire_potion");
pub const RUNE_INK_RECIPE: RecipeId = RecipeId("rune_ink");
pub const SUNBERRY_TART_RECIPE: RecipeId = RecipeId("sunberry_tart");
pub const HEARTY_STEW_RECIPE: RecipeId = RecipeId("hearty_stew");

/// A cauldron recipe: trains Potion Making and can fail into a Spoiled Brew.
const fn brew(
    id: RecipeId,
    inputs: &'static [(ItemId, u32)],
    output: ItemId,
    amount: u32,
    tier: u32,
    min_level: u32,
    xp: f32,
) -> RecipeDef {
    RecipeDef {
        id,
        station: StationKind::Cauldron,
        inputs,
        output,
        amount,
        skill: POTION_MAKING,
        min_level,
        tier,
        xp,
        fails_into: Some(SPOILED_BREW),
    }
}

/// A campfire recipe: trains Cooking and never fails.
const fn cook(
    id: RecipeId,
    inputs: &'static [(ItemId, u32)],
    output: ItemId,
    tier: u32,
    min_level: u32,
    xp: f32,
) -> RecipeDef {
    RecipeDef {
        id,
        station: StationKind::Campfire,
        inputs,
        output,
        amount: 1,
        skill: COOKING,
        min_level,
        tier,
        xp,
        fails_into: None,
    }
}

/// Every recipe, in the order the windows list them.
pub const RECIPES: [RecipeDef; 6] = [
    // --- Cauldron (Potion Making) ---
    brew(
        HEALING_POTION_RECIPE,
        &[(MOSS_HERB, 2), (SUNBERRY, 1)],
        HEALING_POTION,
        1,
        1,
        1,
        20.0,
    ),
    brew(
        FREEZING_POTION_RECIPE,
        &[(FROST_BERRY, 2), (PALE_CAP, 1)],
        FREEZING_POTION,
        1,
        1,
        1,
        20.0,
    ),
    // Tier 2: risky until Potion Making 6 (see `brew_failure_chance`), impossible below 3.
    brew(
        FIRE_POTION_RECIPE,
        &[(RUINSHADE, 2), (SUNBERRY, 1)],
        FIRE_POTION,
        1,
        2,
        3,
        35.0,
    ),
    // The runes module spends Rune Ink when inscribing. Two bottles per brew.
    brew(
        RUNE_INK_RECIPE,
        &[(RUINSHADE, 1), (MOSS_HERB, 1)],
        RUNE_INK,
        2,
        1,
        1,
        15.0,
    ),
    // --- Campfire (Cooking) ---
    cook(
        SUNBERRY_TART_RECIPE,
        &[(SUNBERRY, 3)],
        SUNBERRY_TART,
        1,
        1,
        15.0,
    ),
    cook(
        HEARTY_STEW_RECIPE,
        &[(MOSS_HERB, 2), (PALE_CAP, 1), (FROST_BERRY, 1)],
        HEARTY_STEW,
        1,
        2,
        25.0,
    ),
];

/// Registers every recipe into `Registry<RecipeDef>`.
pub fn register(app: &mut App) {
    for recipe in RECIPES {
        app.register_content(recipe);
    }
}

/// Problems with the recipes, as readable lines (empty = all good): unknown items or skills,
/// a station that can't craft, empty inputs or zero amounts. Logged at startup and checked by
/// a test, like `core::validation` does for the rest of the content.
pub fn validate_recipes(
    recipes: &Registry<RecipeDef>,
    items: &Registry<ItemDef>,
    skills: &Registry<SkillDef>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for recipe in recipes.iter() {
        let id = recipe.id;
        if !matches!(
            recipe.station,
            StationKind::Cauldron | StationKind::Campfire
        ) {
            errors.push(format!(
                "recipe {id}: crafting has no {:?} window",
                recipe.station
            ));
        }
        if recipe.inputs.is_empty() {
            errors.push(format!("recipe {id}: no ingredients"));
        }
        if recipe.amount == 0 {
            errors.push(format!("recipe {id}: makes nothing (amount 0)"));
        }
        let outputs = std::iter::once(recipe.output).chain(recipe.fails_into);
        let inputs = recipe.inputs.iter().map(|&(item, _)| item);
        for item in inputs.chain(outputs) {
            if !items.contains(item) {
                errors.push(format!("recipe {id}: unknown item {item}"));
            }
        }
        for &(item, amount) in recipe.inputs {
            if amount == 0 {
                errors.push(format!("recipe {id}: needs 0 × {item}"));
            }
        }
        if !skills.contains(recipe.skill) {
            errors.push(format!("recipe {id}: unknown skill {}", recipe.skill));
        }
    }
    errors
}

/// Startup: logs recipe problems (like `core::validation::log_content_errors`).
pub fn log_recipe_errors(
    recipes: Res<Registry<RecipeDef>>,
    items: Res<Registry<ItemDef>>,
    skills: Res<Registry<SkillDef>>,
) {
    for error in validate_recipes(&recipes, &items, &skills) {
        error!("{error}");
    }
}
