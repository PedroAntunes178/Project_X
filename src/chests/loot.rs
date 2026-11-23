//! Rolling a chest's contents from its loot table. Pure functions: no ECS, no side effects, so
//! they are easy to test with a fixed seed.
//!
//! The randomness comes in as an argument. The game passes
//! `RunRng::for_floor(depth, "chest_<spawn index>")`, so a chest holds the same things for a
//! given seed, whenever (and however often) it's opened and whatever was opened before it.

use rand::{Rng, RngExt};

use super::api::Loot;
use super::api::{LootCategory, LootContext, LootEntry, LootPick, LootTableDef};
use crate::core::difficulty::{loot_rarity_bonus, loot_tier, price};
use crate::core::ids::ItemId;
use crate::core::items::{ItemDef, ItemKind};

/// Chance of a Past Knowledge Orb when the chest stands on the floor where the past life died.
const ORB_CHANCE_AT_DEATH_DEPTH: f32 = 0.3;
/// How quickly the orb chance falls off with every floor between the chest and that depth.
const ORB_FALLOFF_PER_FLOOR: f32 = 0.5;

/// Rolls what one chest holds: the items first (in roll order, equal stackable items merged),
/// then the gold, if any.
///
/// Order of the random draws (keep it stable, or every seed's chests change): gold, number of
/// rolls, then for each roll the entry (and the item, for `LootPick::Any`) and the amount, and
/// finally the orb.
pub fn roll_loot(table: &LootTableDef, ctx: &LootContext, rng: &mut impl Rng) -> Vec<Loot> {
    let gold = price(roll_range(rng, table.gold), ctx.depth);
    let rolls = roll_range(rng, table.rolls);

    // Entries that can drop here, with their weight on this floor.
    let candidates: Vec<(&LootEntry, f32)> = table
        .entries
        .iter()
        .filter(|entry| entry.depths.contains(ctx.depth) && can_drop(entry.pick, ctx))
        .map(|entry| (entry, entry_weight(entry, ctx.depth)))
        .filter(|(_, weight)| weight.is_finite() && *weight > 0.0)
        .collect();

    let mut drops: Vec<Loot> = Vec::new();
    for _ in 0..rolls {
        let Some(entry) = pick_weighted(rng, &candidates) else {
            break; // nothing in this table drops on this floor
        };
        let Some(item) = resolve(entry.pick, ctx, rng) else {
            continue;
        };
        let Some(def) = ctx.items.get(item) else {
            continue;
        };
        let amount = roll_range(rng, entry.amount).clamp(1, def.max_stack.max(1));
        add_item(&mut drops, def, amount);
    }

    // The orb is rolled on its own (always drawing the number keeps the stream stable).
    let orb_roll: f32 = rng.random();
    if let Some(orb) = table.orb
        && orb_roll < past_knowledge_orb_chance(ctx.depth, ctx.past_death_depth)
        && let Some(def) = ctx.items.get(orb)
    {
        add_item(&mut drops, def, 1);
    }

    if gold > 0 {
        drops.push(Loot::Gold(gold));
    }
    drops
}

/// **Phase 2 hook.** The chance (0..1) that a chest able to hold an orb (`LootTableDef::orb`)
/// holds a Past Knowledge Orb, given the depth where the past life died (see
/// `docs/design/past-life.md`):
///
/// - no past life (`None`, the first run on a profile) → never;
/// - on the floor where the past life died → `ORB_CHANCE_AT_DEATH_DEPTH` (30%);
/// - every floor away from it (above or below) makes it rarer: 15% two floors away, 5% ten
///   floors away. So orbs are rare on early floors and reward going back down.
///
/// Until Phase 2 (when using an orb does something), the chests module always passes `None`.
pub fn past_knowledge_orb_chance(depth: u32, past_death_depth: Option<u32>) -> f32 {
    let Some(death) = past_death_depth else {
        return 0.0;
    };
    let distance = depth.abs_diff(death) as f32;
    ORB_CHANCE_AT_DEATH_DEPTH / (1.0 + ORB_FALLOFF_PER_FLOOR * distance)
}

/// The tier that decides on which floors an item drops. A rune's tier is that of the ability it
/// teaches (so a powerful spell isn't found on floor 1 because its rune item was left at tier 1).
pub fn drop_tier(def: &ItemDef, ctx: &LootContext) -> u32 {
    match &def.kind {
        ItemKind::Rune(rune) => ctx
            .abilities
            .get(rune.ability)
            .map_or(def.tier, |ability| ability.tier.max(def.tier)),
        _ => def.tier,
    }
}

/// Whether an item of `category` is that kind of item.
pub fn in_category(def: &ItemDef, category: LootCategory) -> bool {
    matches!(
        (category, &def.kind),
        (LootCategory::Rune, ItemKind::Rune(_))
            | (LootCategory::Backpack, ItemKind::Backpack { .. })
            | (LootCategory::Armor, ItemKind::Armor(_))
            | (LootCategory::Weapon, ItemKind::Weapon(_))
            | (LootCategory::Potion, ItemKind::Potion(_))
    )
}

/// The items `LootPick::Any(category)` chooses from on this floor: that kind of item, of the
/// floor's loot tier or the tier below (older junk stops showing up deeper down). In
/// registration order, so the pick is deterministic.
pub fn category_pool(category: LootCategory, ctx: &LootContext) -> Vec<ItemId> {
    let top = loot_tier(ctx.depth);
    let tiers = top.saturating_sub(1)..=top;
    ctx.items
        .iter()
        .filter(|def| in_category(def, category) && tiers.contains(&drop_tier(def, ctx)))
        .map(|def| def.id)
        .collect()
}

/// Can this pick give anything on this floor?
fn can_drop(pick: LootPick, ctx: &LootContext) -> bool {
    match pick {
        LootPick::Item(item) => ctx
            .items
            .get(item)
            .is_some_and(|def| drop_tier(def, ctx) <= loot_tier(ctx.depth)),
        LootPick::Any(category) => !category_pool(category, ctx).is_empty(),
    }
}

/// The entry's weight on floor `depth` (rare entries grow with `loot_rarity_bonus`).
fn entry_weight(entry: &LootEntry, depth: u32) -> f32 {
    if entry.rare {
        entry.weight * loot_rarity_bonus(depth)
    } else {
        entry.weight
    }
}

/// Which item a pick gives.
fn resolve(pick: LootPick, ctx: &LootContext, rng: &mut impl Rng) -> Option<ItemId> {
    match pick {
        LootPick::Item(item) => Some(item),
        LootPick::Any(category) => {
            let pool = category_pool(category, ctx);
            if pool.is_empty() {
                None
            } else {
                Some(pool[rng.random_range(0..pool.len())])
            }
        }
    }
}

/// Adds `amount` of an item, topping up an earlier drop of the same stackable item.
fn add_item(drops: &mut Vec<Loot>, def: &ItemDef, amount: u32) {
    if def.max_stack > 1 {
        for drop in drops.iter_mut() {
            if let Loot::Item {
                item,
                amount: existing,
                instance: None,
            } = drop
                && *item == def.id
                && *existing + amount <= def.max_stack
            {
                *existing += amount;
                return;
            }
        }
    }
    drops.push(Loot::Item {
        item: def.id,
        amount,
        instance: None,
    });
}

/// A number in `min..=max` (a range written backwards counts the same).
fn roll_range(rng: &mut impl Rng, (a, b): (u32, u32)) -> u32 {
    rng.random_range(a.min(b)..=a.max(b))
}

/// One entry, chosen with probability proportional to its weight.
fn pick_weighted<'e>(
    rng: &mut impl Rng,
    candidates: &[(&'e LootEntry, f32)],
) -> Option<&'e LootEntry> {
    let total: f32 = candidates.iter().map(|(_, weight)| weight).sum();
    if candidates.is_empty() || total <= 0.0 {
        return None;
    }
    let mut left = rng.random::<f32>() * total;
    for (entry, weight) in candidates {
        if left < *weight {
            return Some(entry);
        }
        left -= weight;
    }
    // Rounding can leave a sliver past the last entry.
    candidates.last().map(|(entry, _)| *entry)
}
