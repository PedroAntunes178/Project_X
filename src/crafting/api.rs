//! The crafting module's public face: recipes (`RecipeDef` and its registry), the craft request
//! and its outcomes, the system set, and the pure crafting rules (`can_craft`, `craft`...).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").
//! Everything here is built from `core` types, so any module can depend on it.

use bevy::prelude::*;

use crate::core::grid::StationKind;
use crate::core::ids::{ItemId, SkillId};
use crate::core::registry::Definition;

pub use super::rules::{
    BREW_FAILED_MESSAGE, FAILED_BREW_XP_MULTIPLIER, STATION_REACH, can_craft, craft, craft_xp,
    failure_chance, hostile_within, recipes_at, refusal_text, station_name, station_xp_multiplier,
};

/// Identifies a recipe, e.g. `RecipeId("healing_potion")`.
///
/// `core` has a macro for its own ID types, but it is private to `core`; this is the same idea
/// written out by hand: a cheap, copyable name that is easy to read in logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect)]
pub struct RecipeId(pub &'static str);

impl std::fmt::Display for RecipeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// One recipe: what goes in, what comes out, where and with which skill.
///
/// Recipes are content: they live in `Res<Registry<RecipeDef>>` and are looked up by
/// `RecipeId`, so adding a recipe (or a DLC full of them) never touches gameplay code.
#[derive(Debug, Clone)]
pub struct RecipeDef {
    pub id: RecipeId,
    /// Where it is made: `Cauldron` (potions, Rune Ink) or `Campfire` (food).
    pub station: StationKind,
    /// Ingredients used up by one craft, as `(item, amount)`.
    pub inputs: &'static [(ItemId, u32)],
    pub output: ItemId,
    /// How many `output` items one craft makes.
    pub amount: u32,
    /// The skill it uses and trains (`POTION_MAKING` or `COOKING`).
    pub skill: SkillId,
    /// Below this skill level the recipe can't be attempted at all.
    pub min_level: u32,
    /// Difficulty tier: decides the failure chance (`progression::api::brew_failure_chance`)
    /// and how much XP it still teaches as you outgrow it (`difficulty::xp_scale`).
    pub tier: u32,
    /// Skill XP for one craft on-level, before scaling (see `craft_xp`).
    pub xp: f32,
    /// What a failed attempt makes instead (`Some(SPOILED_BREW)` for brews). `None` = this
    /// recipe never fails (cooking).
    pub fails_into: Option<ItemId>,
}

impl Definition for RecipeDef {
    type Id = RecipeId;
    fn id(&self) -> RecipeId {
        self.id
    }
}

/// Why a craft (or opening a station) was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CraftRefusal {
    /// A hostile is within `STATION_HOSTILE_RADIUS` of the crafter.
    EnemiesNear,
    /// The crafter isn't close enough to the station (or it is gone).
    TooFar,
    /// No such recipe in the registry.
    UnknownRecipe,
    /// The recipe is made at another kind of station.
    WrongStation,
    /// The crafter's skill is below the recipe's `min_level`.
    SkillTooLow { needed: u32 },
    /// Not enough of at least one ingredient.
    MissingIngredients,
}

/// The result of one craft, from the pure `craft` function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CraftOutcome {
    /// What was made: the recipe's output, or its `fails_into` item on failure.
    pub output: ItemId,
    pub amount: u32,
    /// The brew failed (ingredients are still used up).
    pub failed: bool,
    /// Skill XP earned (already scaled; see `craft_xp`).
    pub xp: f32,
}

/// Craft `recipe` at `station`. The crafting window sends this; any other input (a co-op
/// client, a test) can too. The crafting module checks everything again before crafting.
#[derive(Message, Debug, Clone, Copy)]
pub struct CraftRequested {
    pub crafter: Entity,
    pub station: Entity,
    pub recipe: RecipeId,
}

/// `crafter` made something (fact). Items, XP and identification were already sent as
/// `ItemConsumed` / `ItemGained` / `SkillXpGained` / `PotionIdentified`; this message is for
/// reactions that care about crafting itself (a sound, a toast, a quest).
#[derive(Message, Debug, Clone, Copy)]
pub struct Crafted {
    pub crafter: Entity,
    pub station: Entity,
    pub recipe: RecipeId,
    pub output: ItemId,
    pub amount: u32,
    /// The brew failed: `output` is the Spoiled Brew.
    pub failed: bool,
}

/// A station couldn't be opened, or a craft couldn't be made (fact). The crafting module shows
/// the reason itself (`refusal_text`); the UI or audio may react too.
#[derive(Message, Debug, Clone, Copy)]
pub struct CraftRefused {
    pub crafter: Entity,
    pub reason: CraftRefusal,
}

/// The crafting systems (all in `Update`: crafting is bookkeeping, it takes no game time).
/// They run before the inventory's systems, so crafted items land in the bag the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CraftingSystems;

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<CraftRequested>();
    app.add_message::<Crafted>();
    app.add_message::<CraftRefused>();
}
