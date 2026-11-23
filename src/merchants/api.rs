//! The merchants module's public face: the trade request the NPCs module sends, the shop
//! intents the shop window sends, the facts it answers with, the shop definitions and the price
//! formulas.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").
//!
//! ```text
//! NPCs ("Trade") ── OpenShopRequested ──> open_shops ──> shop window + `Shopping` on the customer
//! shop window ───── BuyIntent ──────────> handle_buys ───────┐
//! shop window ───── SellIntent ─────────> handle_sells ──────┤──> Traded  (or TradeRefused)
//! shop window ───── IdentifyIntent ─────> handle_identifies ─┘    (+ effects' PotionIdentified)
//! ```

use bevy::prelude::*;

use crate::core::ids::ItemId;

pub use super::rules::{buy_price, identify_fee, roll_stock, sell_price, trade_value};

// ------------------------------------------------------------------------------ requests

/// Open the shop `shop` for `customer` (a request: the merchants module carries it out).
///
/// `shop` is the NPC's name from `core::grid::npc` (`npc::MERCHANT`, `npc::TAVERN_KEEPER`...):
/// it decides what the shop sells. Sent by the NPCs module when the player picks "Trade".
/// A name with no [`ShopDef`] is ignored with a warning; `Res<Registry<ShopDef>>` says which
/// NPCs have a shop (`registry.contains(npc::MERCHANT)`).
#[derive(Message, Debug, Clone, Copy)]
pub struct OpenShopRequested {
    pub customer: Entity,
    pub shop: &'static str,
}

/// Buy `amount` of `item` from the shop `customer` is in (see [`Shopping`]). Sent by the shop
/// window. All or nothing: refused if the shop has fewer left or the customer can't pay for all.
#[derive(Message, Debug, Clone, Copy)]
pub struct BuyIntent {
    pub customer: Entity,
    pub item: ItemId,
    pub amount: u32,
}

/// Sell `amount` of the item in bag slot `slot` (index into `Inventory::slots`) to the shop
/// `customer` is in. `item` is what the window saw in that slot: if the bag changed since, the
/// first slot holding `item` is used instead. Equipped items can't be sold (unequip them first).
#[derive(Message, Debug, Clone, Copy)]
pub struct SellIntent {
    pub customer: Entity,
    pub slot: usize,
    pub item: ItemId,
    pub amount: u32,
}

/// Pay the shop to identify the potion type `potion` (the customer must carry one).
#[derive(Message, Debug, Clone, Copy)]
pub struct IdentifyIntent {
    pub customer: Entity,
    pub potion: ItemId,
}

// ------------------------------------------------------------------------------ facts

/// What a [`Traded`] was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trade {
    Bought,
    Sold,
    /// Paid for identifying a potion type (the effects module records it from `PotionIdentified`).
    Identified,
}

/// A trade happened: gold already changed hands. Audio and the UI can react to it (coins).
/// `gold` is what the customer paid (`Bought`, `Identified`) or received (`Sold`), in total.
#[derive(Message, Debug, Clone, Copy)]
pub struct Traded {
    pub customer: Entity,
    pub shop: &'static str,
    pub trade: Trade,
    pub item: ItemId,
    pub amount: u32,
    pub gold: u32,
}

/// Why a trade didn't happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeRefusal {
    /// The customer has no open shop (window closed, or never opened).
    NotShopping,
    /// The shop doesn't sell that item (or no longer has that many).
    NotInStock,
    NotEnoughGold {
        price: u32,
    },
    /// The customer doesn't carry that (many).
    NotCarried,
    /// Worth nothing to a merchant (Tower Key, Iron Keys, Past Knowledge Orb...).
    Worthless,
    /// This shop doesn't identify potions (only the merchant does).
    NoIdentifying,
    NotAPotion,
    AlreadyIdentified,
    /// Buying it would make the customer too heavy to carry it (`ENCUMBERED_LIMIT`).
    TooHeavy,
}

impl TradeRefusal {
    /// What the shop window shows.
    pub fn text(self) -> String {
        match self {
            TradeRefusal::NotShopping => "You're not at a shop.".into(),
            TradeRefusal::NotInStock => "That's sold out.".into(),
            TradeRefusal::NotEnoughGold { price } => format!("You need {price} gold for that."),
            TradeRefusal::NotCarried => "You don't have that any more.".into(),
            TradeRefusal::Worthless => "\"I can't give you anything for that.\"".into(),
            TradeRefusal::NoIdentifying => "\"Ask a merchant about potions.\"".into(),
            TradeRefusal::NotAPotion => "Only potions can be identified.".into(),
            TradeRefusal::AlreadyIdentified => "You already know that potion.".into(),
            TradeRefusal::TooHeavy => "You can't carry that much.".into(),
        }
    }
}

/// A trade was refused (sent instead of [`Traded`]). The shop window shows `reason.text()`;
/// audio may play the UI error sound.
#[derive(Message, Debug, Clone, Copy)]
pub struct TradeRefused {
    pub customer: Entity,
    pub reason: TradeRefusal,
}

// ------------------------------------------------------------------------------ components

/// On a customer while their shop window is open: which shop, and the depth that sets prices
/// and stock. Added by `OpenShopRequested`, removed when the window closes (Close, Esc, death).
/// Trade intents from a customer without it are refused.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shopping {
    pub shop: &'static str,
    pub depth: u32,
    /// The shop window's root entity.
    pub window: Entity,
}

// ------------------------------------------------------------------------------ shops

/// A group of items a shop deals in, decided by the item's kind, so new content (a DLC rune,
/// a new dish) shows up in shops without touching this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WareKind {
    Weapon,
    Armor,
    Backpack,
    Rune,
    Potion,
    Food,
    Tool,
    Material,
    Ingredient,
}

/// One entry in a shop's list: a single item, or every registered item of a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ware {
    Item(ItemId),
    Kind(WareKind),
}

/// What a shop sells. Registered in `Registry<ShopDef>` (by `MerchantsPlugin`), keyed by the
/// NPC name that runs it (`core::grid::npc`).
///
/// The stock of a shop on a floor is rolled once per run (`roll_stock`):
/// - `basics` are always there and never run out (any tier);
/// - `picks` items are drawn from `wares` (only tiers up to `difficulty::loot_tier(depth)`),
///   1–3 of each stackable item, 1 of each piece of gear. Bought out = gone for this run.
///
/// Items worth nothing (`value` 0) and the `exclude`d ones are never sold.
#[derive(Debug, Clone)]
pub struct ShopDef {
    /// The NPC name (`npc::MERCHANT`...).
    pub id: &'static str,
    /// Window title.
    pub name: &'static str,
    /// The line under the title.
    pub greeting: &'static str,
    pub basics: &'static [Ware],
    pub wares: &'static [Ware],
    pub picks: u32,
    pub exclude: &'static [ItemId],
    /// Price multipliers for single items (Rune Ink costs more than brewing it).
    pub markups: &'static [(ItemId, f32)],
    /// Whether this shop identifies potions for a fee.
    pub identifies: bool,
}

impl ShopDef {
    /// The price multiplier for `item` in this shop (1.0 unless marked up).
    pub fn markup(&self, item: ItemId) -> f32 {
        self.markups
            .iter()
            .find(|(id, _)| *id == item)
            .map_or(1.0, |(_, markup)| *markup)
    }
}

impl crate::core::registry::Definition for ShopDef {
    type Id = &'static str;
    fn id(&self) -> &'static str {
        self.id
    }
}

/// One line of a shop's stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StockEntry {
    pub item: ItemId,
    /// How many are left; `None` = never runs out (the shop's basics).
    pub left: Option<u32>,
}

// ------------------------------------------------------------------------------ sets

/// The merchants module's `Update` systems (bookkeeping: they run while the shop window freezes
/// single-player). Trades run before `inventory::api::InventorySystems`, so bought items are in
/// the bag the same frame; the window is rebuilt after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MerchantsSystems;

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<OpenShopRequested>()
        .add_message::<BuyIntent>()
        .add_message::<SellIntent>()
        .add_message::<IdentifyIntent>()
        .add_message::<Traded>()
        .add_message::<TradeRefused>();
}
