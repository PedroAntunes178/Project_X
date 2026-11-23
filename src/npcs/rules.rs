//! Pure rules of the NPCs module: no ECS access, no side effects, easy to test.
//!
//! - The healer's prices ([`heal_fee`], [`heal_quote`]).
//! - The tavern keeper's boss hints ([`boss_hint`], [`rough_floor`]).
//! - What the greeter hands out ([`STARTER_ITEMS`], [`tutorial_rune`]...). The weapons it
//!   offers are in its dialogue tree (`dialogue.rs`).

use crate::content::items::{HEALING_POTION, TRAVELER_GARB};
use crate::core::abilities::{AbilityDef, AbilityFits, AbilityKind};
use crate::core::difficulty::price;
use crate::core::ids::{ItemId, MonsterId};
use crate::core::items::{ItemDef, ItemKind};
use crate::core::registry::Registry;
use crate::core::tower::{BOSS_OFFSET, FloorKind, MINI_BOSS_OFFSET, PATTERN_LENGTH, TowerPlan};

// ------------------------------------------------------------------------------ greeter

/// What the preset kit and the end of the tutorial give besides the weapon and the Tower Key:
/// basic clothes and two healing potions.
pub const STARTER_ITEMS: &[(ItemId, u32)] = &[(TRAVELER_GARB, 1), (HEALING_POTION, 2)];

/// Gold that comes with the starter items (enough for a heal or a safe rune reading).
pub const STARTER_GOLD: u32 = 20;

/// Extra gold for finishing every lesson of the tutorial instead of skipping.
pub const TUTORIAL_BONUS_GOLD: u32 = 25;

/// The rune the greeter hands out with the tutorial: the lowest-tier active ability that fits
/// `weapon`'s family, so it can be read safely and inscribed into the weapon right away.
///
/// Found from the registries (not a hard-coded list), so a new weapon family gets its own
/// tutorial rune automatically. Ties go to the first rune registered. `None` when nothing fits.
pub fn tutorial_rune(
    weapon: &ItemDef,
    items: &Registry<ItemDef>,
    abilities: &Registry<AbilityDef>,
) -> Option<ItemId> {
    let ItemKind::Weapon(info) = &weapon.kind else {
        return None;
    };
    items
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Rune(rune) => Some((item.id, abilities.get(rune.ability)?)),
            _ => None,
        })
        .filter(|(_, ability)| {
            ability.kind == AbilityKind::Active
                && !ability.curse
                && ability.fits == AbilityFits::Weapon(info.proficiency)
        })
        // `min_by_key` keeps the first of equal keys: registration order breaks ties.
        .min_by_key(|(_, ability)| ability.tier)
        .map(|(rune, _)| rune)
}

// ------------------------------------------------------------------------------ healer

/// The healer's base price: gold per point of health healed, before depth scaling.
pub const HEAL_GOLD_PER_HP: f32 = 0.25;

/// What healing `hp` points of health costs in a city at `depth`. At least 1 gold for any
/// healing at all; deeper cities charge more, like merchants (`difficulty::price`).
pub fn heal_fee(hp: f32, depth: u32) -> u32 {
    if hp.is_nan() || hp <= 0.0 {
        return 0; // nothing to heal, nothing to pay
    }
    let base = (hp * HEAL_GOLD_PER_HP).ceil() as u32;
    price(base, depth).max(1)
}

/// What the healer offers: `amount` health for `fee` gold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HealQuote {
    pub amount: f32,
    pub fee: u32,
}

/// The best heal `gold` can buy for someone at `current` of `max` health, in a city at `depth`:
/// all the missing health if affordable, otherwise as many whole points as the gold covers.
/// `None` when nothing is missing or not even one point is affordable.
pub fn heal_quote(current: f32, max: f32, gold: u32, depth: u32) -> Option<HealQuote> {
    let missing = max - current;
    if missing.is_nan() || missing <= 0.0 {
        return None;
    }
    let full = heal_fee(missing, depth);
    if full <= gold {
        return Some(HealQuote {
            amount: missing,
            fee: full,
        });
    }
    // `heal_fee` only grows with `hp`, so search for the most whole points `gold` covers.
    let (mut low, mut high) = (0u32, missing.floor() as u32);
    while low < high {
        let mid = (low + high).div_ceil(2);
        if heal_fee(mid as f32, depth) <= gold {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    (low > 0).then(|| HealQuote {
        amount: low as f32,
        fee: heal_fee(low as f32, depth),
    })
}

// ------------------------------------------------------------------------------ tavern

/// The floor the tower's pattern "nominally" puts something on, near `actual`: the closest
/// floor whose number ends like `offset` (bosses: a multiple of 10; mini-bosses: ending in 7).
/// Bosses really sit ±1 around it, so this is how a rumour would put it: "around floor 10".
pub fn rough_floor(actual: u32, offset: u32) -> u32 {
    let pattern = PATTERN_LENGTH as i64;
    let actual_i = actual as i64;
    let ending = (offset % PATTERN_LENGTH) as i64;
    // The highest floor at or below `actual` ending like `offset`...
    let below = actual_i - (actual_i - ending).rem_euclid(pattern);
    // ...or the next one up, whichever is closer.
    let nearest = if actual_i - below > pattern / 2 {
        below + pattern
    } else {
        below
    };
    if nearest <= 0 { actual } else { nearest as u32 }
}

/// What the tavern keeper says about the bosses below `depth`.
///
/// Rumours are rough on purpose: a normal boss is placed "around" its nominal floor (it really
/// sits ±1 from it), the final boss at its exact floor. A mini-boss on the way is mentioned too.
/// `name` gives a monster's display name.
pub fn boss_hint<'a>(plan: &TowerPlan, depth: u32, name: impl Fn(MonsterId) -> &'a str) -> String {
    let below = || plan.floors.iter().filter(move |f| f.depth > depth);
    let Some(boss_floor) = below().find(|f| f.kind == FloorKind::Boss) else {
        return "There's nothing left below you but the bottom of the tower. \
                Nobody has come back from there to tell me about it."
            .into();
    };
    let boss = boss_floor
        .boss
        .map_or("something big".to_string(), |b| format!("the {}", name(b)));
    let mut hint = if plan.is_final_floor(boss_floor.depth) {
        format!(
            "Every climber dreams of the very bottom: floor {}. They say {boss} waits there, \
             at the heart of the tower.",
            boss_floor.depth
        )
    } else {
        format!(
            "Folk who came back up whisper about {boss}. It waits somewhere around floor {}.",
            rough_floor(boss_floor.depth, BOSS_OFFSET)
        )
    };
    let mini_boss = below()
        .take_while(|f| f.depth < boss_floor.depth)
        .find_map(|f| f.mini_boss.map(|m| (f.depth, m)));
    if let Some((floor, monster)) = mini_boss {
        hint.push_str(&format!(
            " And watch out for the {} prowling around floor {} on the way.",
            name(monster),
            rough_floor(floor, MINI_BOSS_OFFSET)
        ));
    }
    hint
}
