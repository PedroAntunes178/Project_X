//! Pure rules: prices and the stock roll. No ECS access and no side effects, so they're easy
//! to test and other modules can call them (re-exported from `api.rs`).

use rand::RngExt;

use super::api::{ShopDef, StockEntry, Ware, WareKind};
use crate::core::difficulty::{loot_tier, price};
use crate::core::ids::ItemId;
use crate::core::items::{ItemDef, ItemKind, KeyKind};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;

// The three balance numbers below belong in `core/difficulty.rs` (proposed in the task
// report); they live here until then because task agents don't edit `core`.

/// A merchant pays this fraction of an item's price when buying it from you.
pub const SELL_FRACTION: f32 = 0.4;

/// Base value of a potion you haven't identified, whatever it really is: both ways, so prices
/// never give away which potion an "Unknown Potion" is. A bit under a Healing Potion's value
/// (an unknown potion is a gamble for the merchant too).
pub const UNKNOWN_POTION_VALUE: u32 = 20;

/// Base value of identifying one potion type (scaled by depth like any price).
pub const IDENTIFY_FEE_VALUE: u32 = 15;

/// What `def` is worth when trading, before depth: its `value`, except that unidentified
/// potions are all worth `UNKNOWN_POTION_VALUE` (`identified` only matters for potions).
pub fn trade_value(def: &ItemDef, identified: bool) -> u32 {
    match def.kind {
        ItemKind::Potion(_) if !identified && def.value > 0 => UNKNOWN_POTION_VALUE,
        _ => def.value,
    }
}

/// What one item of trade value `value` costs in a shop at `depth`, with the shop's `markup`
/// for it (1.0 = none). At least 1 gold.
pub fn buy_price(value: u32, depth: u32, markup: f32) -> u32 {
    let marked_up = price(value, depth) as f32 * markup.max(0.0);
    (marked_up.round() as u32).max(1)
}

/// What a shop at `depth` pays for one item of trade value `value`: `SELL_FRACTION` of its
/// price, rounded down but at least 1 gold. Worthless items (`value` 0) fetch 0: shops refuse them.
pub fn sell_price(value: u32, depth: u32) -> u32 {
    if value == 0 {
        return 0;
    }
    ((price(value, depth) as f32 * SELL_FRACTION).floor() as u32).max(1)
}

/// What identifying one potion type costs at `depth`.
pub fn identify_fee(depth: u32) -> u32 {
    price(IDENTIFY_FEE_VALUE, depth)
}

/// True if `def` belongs to `kind`.
fn is_kind(def: &ItemDef, kind: WareKind) -> bool {
    matches!(
        (kind, &def.kind),
        (WareKind::Weapon, ItemKind::Weapon(_))
            | (WareKind::Armor, ItemKind::Armor(_))
            | (WareKind::Backpack, ItemKind::Backpack { .. })
            | (WareKind::Rune, ItemKind::Rune(_))
            | (WareKind::Potion, ItemKind::Potion(_))
            | (WareKind::Food, ItemKind::Food { .. })
            | (WareKind::Tool, ItemKind::Tool { .. })
            | (WareKind::Material, ItemKind::Material)
            | (WareKind::Ingredient, ItemKind::Ingredient)
    )
}

/// True if a shop may sell `def` at all: it's worth something, isn't excluded, and isn't a
/// floor-bound or quest key (only Gold Keys are traded).
fn sellable_by(shop: &ShopDef, def: &ItemDef) -> bool {
    let special_key = matches!(def.kind, ItemKind::Key(kind) if kind != KeyKind::Gold);
    def.value > 0 && !special_key && !shop.exclude.contains(&def.id)
}

/// Every item in `wares` that `shop` may sell and `accept` lets through, each once, in
/// registry order (so the result is the same every time: important for the seeded roll).
fn expand(
    shop: &ShopDef,
    wares: &[Ware],
    items: &Registry<ItemDef>,
    accept: impl Fn(&ItemDef) -> bool,
) -> Vec<ItemId> {
    items
        .iter()
        .filter(|def| {
            wares.iter().any(|ware| match *ware {
                Ware::Item(id) => id == def.id,
                Ware::Kind(kind) => is_kind(def, kind),
            })
        })
        .filter(|def| sellable_by(shop, def) && accept(def))
        .map(|def| def.id)
        .collect()
}

/// The stock of `shop` on floor `depth` in the run seeded by `run_rng`. The same seed, shop and
/// depth always give the same stock (the stream is `for_floor(depth, "shop_<id>")`).
///
/// Basics first (never run out), then `shop.picks` random wares of tier ≤ `loot_tier(depth)`.
pub fn roll_stock(
    shop: &ShopDef,
    items: &Registry<ItemDef>,
    run_rng: &RunRng,
    depth: u32,
) -> Vec<StockEntry> {
    let basics = expand(shop, shop.basics, items, |_| true);
    let tier = loot_tier(depth);
    let mut pool = expand(shop, shop.wares, items, |def| {
        def.tier <= tier && !basics.contains(&def.id)
    });

    let mut stock: Vec<StockEntry> = basics
        .into_iter()
        .map(|item| StockEntry { item, left: None })
        .collect();

    let mut rng = run_rng.for_floor(depth, &format!("shop_{}", shop.id));
    for _ in 0..shop.picks {
        if pool.is_empty() {
            break;
        }
        // Draw without putting back: `swap_remove` takes the item out of the pool.
        let item = pool.swap_remove(rng.random_range(0..pool.len()));
        let max_stack = items.get(item).map_or(1, |def| def.max_stack);
        let amount = if max_stack > 1 {
            rng.random_range(1..=max_stack.min(3))
        } else {
            1
        };
        stock.push(StockEntry {
            item,
            left: Some(amount),
        });
    }
    stock
}
