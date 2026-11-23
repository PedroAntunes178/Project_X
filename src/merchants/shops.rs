//! The base game's shops: what each shopkeeper sells. Like crafting's recipes, these are
//! definitions that name content by its constants; `MerchantsPlugin` registers them into
//! `Registry<ShopDef>`. A DLC could register more shops (or another NPC's) the same way.

use bevy::prelude::*;

use super::api::{ShopDef, Ware, WareKind};
use crate::content::items::{GOLD_KEY, HEALING_POTION, RUNE_INK, SPOILED_BREW};
use crate::core::grid::npc;
use crate::core::registry::RegisterContent;

/// Rune Ink costs this much more than its value: buying is the lazy way, brewing (1 Ruinshade
/// + 1 Moss Herb for 2 ink) the cheap one.
pub const RUNE_INK_MARKUP: f32 = 1.5;

/// The city merchant: cheap basics (ink, healing potions) and a seeded selection of gear,
/// backpacks, runes (sold unread), potions, tools and Gold Keys. Identifies potions for a fee.
pub const MERCHANT_SHOP: ShopDef = ShopDef {
    id: npc::MERCHANT,
    name: "Merchant",
    greeting: "\"Have a look. Fair prices, mostly.\"",
    basics: &[Ware::Item(RUNE_INK), Ware::Item(HEALING_POTION)],
    wares: &[
        Ware::Kind(WareKind::Weapon),
        Ware::Kind(WareKind::Armor),
        Ware::Kind(WareKind::Backpack),
        Ware::Kind(WareKind::Rune),
        Ware::Kind(WareKind::Potion),
        Ware::Kind(WareKind::Tool),
        Ware::Item(GOLD_KEY),
    ],
    picks: 6,
    // Nobody sells you a failed brew.
    exclude: &[SPOILED_BREW],
    markups: &[(RUNE_INK, RUNE_INK_MARKUP)],
    identifies: true,
};

/// The tavern keeper: every dish, always. (No drinks exist yet: they'll be `Food` items and
/// show up here by themselves.)
pub const TAVERN_SHOP: ShopDef = ShopDef {
    id: npc::TAVERN_KEEPER,
    name: "Tavern",
    greeting: "\"Sit, eat. You look like you need it.\"",
    basics: &[Ware::Kind(WareKind::Food)],
    wares: &[],
    picks: 0,
    exclude: &[],
    markups: &[],
    identifies: false,
};

/// Every shop of the base game.
pub const SHOPS: [ShopDef; 2] = [MERCHANT_SHOP, TAVERN_SHOP];

/// Registers the base game's shops.
pub fn register(app: &mut App) {
    for shop in SHOPS {
        app.register_content(shop);
    }
}
