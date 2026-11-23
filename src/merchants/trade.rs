//! The trade systems: opening shops, buying, selling, identifying, and closing.
//!
//! Trading takes no gameplay time, so it is *bookkeeping*: these systems run in `Update` during
//! a run, also while the shop window freezes single-player (see "Two clocks" in `CLAUDE.md`).
//!
//! ## How gold and items move
//! - **Gold** is changed directly on the customer's `Gold` (like the runes module's fees), so a
//!   second click in the same frame already sees the lower balance.
//! - **Bought items** go through `ItemGained`: the inventory module owns the bag (stacking,
//!   weight, auto-equipping into an empty slot). These systems run *before* the inventory's, so
//!   the item is in the bag the same frame.
//! - **Sold items** are taken straight out of `Inventory::slots`. `ItemConsumed` doesn't fit:
//!   it means "used up" (audio plays a drinking or eating sound for it) and it removes *some*
//!   item with that ID, while selling must remove the exact slot the player clicked (which of
//!   your two swords, with which runes inscribed).

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::api::{
    BuyIntent, IdentifyIntent, OpenShopRequested, SellIntent, ShopDef, Shopping, StockEntry, Trade,
    TradeRefusal, TradeRefused, Traded, buy_price, identify_fee, roll_stock, sell_price,
    trade_value,
};
use super::window::{ShopWindow, spawn_shop_window};
use crate::core::components::Dead;
use crate::core::equipment::CarryLoad;
use crate::core::ids::ItemId;
use crate::core::items::{Gold, Inventory, InventorySlot, ItemDef, ItemKind};
use crate::core::messages::ItemGained;
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::RunState;
use crate::effects::api::PotionIdentified;
use crate::inventory::api::amount_within_weight_limit;

/// Every shop's stock this run, rolled the first time the shop opens on a floor and remembered
/// (so bought-out wares stay gone if you come back with a Returning Feather). Keyed by
/// (depth, shop). Cleared when a run starts.
#[derive(Resource, Debug, Default)]
pub struct ShopStocks(pub HashMap<(u32, &'static str), Vec<StockEntry>>);

impl ShopStocks {
    /// The stock of `shop` at `depth`, rolled now if this is its first opening.
    pub fn get_or_roll(
        &mut self,
        shop: &ShopDef,
        depth: u32,
        items: &Registry<ItemDef>,
        run_rng: &RunRng,
    ) -> &mut Vec<StockEntry> {
        self.0
            .entry((depth, shop.id))
            .or_insert_with(|| roll_stock(shop, items, run_rng, depth))
    }

    /// The stock of `shop` at `depth`, if it was rolled.
    pub fn get(&self, depth: u32, shop: &'static str) -> Option<&Vec<StockEntry>> {
        self.0.get(&(depth, shop))
    }
}

/// A new run: forget every shop's stock.
pub(super) fn reset_stocks(mut stocks: ResMut<ShopStocks>) {
    stocks.0.clear();
}

/// The read-only things every trade needs, bundled into one system parameter.
///
/// `#[derive(SystemParam)]` turns a struct of system parameters into one parameter.
#[derive(SystemParam)]
pub(super) struct Market<'w> {
    shops: Res<'w, Registry<ShopDef>>,
    items: Res<'w, Registry<ItemDef>>,
    run: Option<Res<'w, RunState>>,
}

impl Market<'_> {
    /// True if `item` is a potion type identified this run (always true for non-potions).
    fn identified(&self, def: &ItemDef) -> bool {
        !matches!(def.kind, ItemKind::Potion(_))
            || self
                .run
                .as_ref()
                .is_some_and(|run| run.potions.is_identified(def.id))
    }
}

/// Characters that can shop (they have a purse and a bag), with their current shop if any and
/// whether they're dead. A `type` alias keeps the system signature readable (and clippy happy).
type Customers<'w, 's> =
    Query<'w, 's, (Option<&'static Shopping>, Has<Dead>), (With<Gold>, With<Inventory>)>;

/// `OpenShopRequested` → roll the stock if needed, open the window, mark the customer as
/// `Shopping`. Asking again while a shop is open replaces that window.
#[allow(clippy::too_many_arguments)]
pub(super) fn open_shops(
    mut commands: Commands,
    mut requests: MessageReader<OpenShopRequested>,
    market: Market,
    run_rng: Option<Res<RunRng>>,
    mut stocks: ResMut<ShopStocks>,
    customers: Customers,
) {
    for request in requests.read() {
        let Some(shop) = market.shops.get(request.shop) else {
            warn!(
                "OpenShopRequested for '{}', which has no shop",
                request.shop
            );
            continue;
        };
        let Ok((shopping, dead)) = customers.get(request.customer) else {
            warn!("{} can't shop: no Gold or Inventory", request.customer);
            continue;
        };
        if dead {
            continue;
        }
        if let Some(old) = shopping {
            commands.entity(old.window).try_despawn();
        }
        let depth = market.run.as_ref().map_or(0, |run| run.depth);
        let run_rng = run_rng.as_deref().copied().unwrap_or(RunRng::new(0));
        stocks.get_or_roll(shop, depth, &market.items, &run_rng);

        let window = spawn_shop_window(&mut commands, request.customer);
        commands.entity(request.customer).insert(Shopping {
            shop: shop.id,
            depth,
            window,
        });
        debug!(
            "{} opened the {} at depth {depth}",
            request.customer, shop.id
        );
    }
}

/// Removes `Shopping` from customers whose window was closed (Close button, Esc), and closes
/// the window of customers who died or no longer exist.
pub(super) fn close_shops(
    mut commands: Commands,
    customers: Query<(Entity, &Shopping, Has<Dead>)>,
    windows: Query<(Entity, &ShopWindow)>,
) {
    for (customer, shopping, dead) in &customers {
        if dead || !windows.contains(shopping.window) {
            commands.entity(shopping.window).try_despawn();
            commands.entity(customer).remove::<Shopping>();
        }
    }
    // A window whose customer is gone (despawned) can't be found from the customer's side.
    for (window, shop_window) in &windows {
        if !customers.contains(shop_window.customer) {
            commands.entity(window).try_despawn();
        }
    }
}

/// Writes a refusal (and logs it for the bug report).
fn refuse(refused: &mut MessageWriter<TradeRefused>, customer: Entity, reason: TradeRefusal) {
    debug!("merchants: {customer} refused: {reason:?}");
    refused.write(TradeRefused { customer, reason });
}

/// `BuyIntent` → check stock and gold, take the gold, hand over the item (`ItemGained`).
pub(super) fn handle_buys(
    mut intents: MessageReader<BuyIntent>,
    market: Market,
    mut stocks: ResMut<ShopStocks>,
    mut customers: Query<(&Shopping, &mut Gold, Option<&CarryLoad>)>,
    mut gained: MessageWriter<ItemGained>,
    mut traded: MessageWriter<Traded>,
    mut refused: MessageWriter<TradeRefused>,
) {
    for intent in intents.read() {
        let customer = intent.customer;
        let Ok((shopping, mut gold, load)) = customers.get_mut(customer) else {
            refuse(&mut refused, customer, TradeRefusal::NotShopping);
            continue;
        };
        let (Some(shop), Some(def)) = (
            market.shops.get(shopping.shop),
            market.items.get(intent.item),
        ) else {
            refuse(&mut refused, customer, TradeRefusal::NotInStock);
            continue;
        };
        let Some(stock) = stocks.0.get_mut(&(shopping.depth, shopping.shop)) else {
            refuse(&mut refused, customer, TradeRefusal::NotInStock);
            continue;
        };
        let Some(index) = stock.iter().position(|e| e.item == intent.item) else {
            refuse(&mut refused, customer, TradeRefusal::NotInStock);
            continue;
        };
        if intent.amount == 0 || stock[index].left.is_some_and(|left| left < intent.amount) {
            refuse(&mut refused, customer, TradeRefusal::NotInStock);
            continue;
        }
        let each = buy_price(
            trade_value(def, market.identified(def)),
            shopping.depth,
            shop.markup(def.id),
        );
        let total = each.saturating_mul(intent.amount);
        if gold.0 < total {
            refuse(
                &mut refused,
                customer,
                TradeRefusal::NotEnoughGold { price: total },
            );
            continue;
        }
        // Refuse instead of dropping what doesn't fit at the customer's feet.
        if load.is_some_and(|load| {
            amount_within_weight_limit(load.weight, load.capacity, def.weight, intent.amount)
                < intent.amount
        }) {
            refuse(&mut refused, customer, TradeRefusal::TooHeavy);
            continue;
        }

        gold.0 -= total;
        if let Some(left) = stock[index].left.as_mut() {
            *left -= intent.amount;
            // Sold out: gone from the list (basics, `None`, never sell out).
            if *left == 0 {
                stock.remove(index);
            }
        }
        gained.write(ItemGained::stack(customer, def.id, intent.amount));
        traded.write(Traded {
            customer,
            shop: shop.id,
            trade: Trade::Bought,
            item: def.id,
            amount: intent.amount,
            gold: total,
        });
    }
}

/// The bag slot to sell from: `slot` if it still holds `item`, otherwise the first that does.
fn slot_holding(inventory: &Inventory, slot: usize, item: ItemId) -> Option<usize> {
    let holds = |s: &InventorySlot| match s {
        InventorySlot::Stack { item: id, .. } => *id == item,
        InventorySlot::Unique(instance) => instance.item == item,
    };
    if inventory.slots.get(slot).is_some_and(holds) {
        return Some(slot);
    }
    inventory.slots.iter().position(holds)
}

/// Takes `amount` items out of bag slot `index`. Returns false (and changes nothing) if the
/// slot holds fewer. A slot left empty is removed, like the inventory module does.
fn take_from_slot(inventory: &mut Inventory, index: usize, amount: u32) -> bool {
    match inventory.slots.get_mut(index) {
        Some(InventorySlot::Stack { amount: held, .. }) if *held >= amount => {
            *held -= amount;
            if *held == 0 {
                inventory.slots.remove(index);
            }
            true
        }
        Some(InventorySlot::Unique(_)) if amount == 1 => {
            inventory.slots.remove(index);
            true
        }
        _ => false,
    }
}

/// `SellIntent` → take the items out of the bag, pay the customer.
pub(super) fn handle_sells(
    mut intents: MessageReader<SellIntent>,
    market: Market,
    mut customers: Query<(&Shopping, &mut Gold, &mut Inventory)>,
    mut traded: MessageWriter<Traded>,
    mut refused: MessageWriter<TradeRefused>,
) {
    for intent in intents.read() {
        let customer = intent.customer;
        let Ok((shopping, mut gold, mut inventory)) = customers.get_mut(customer) else {
            refuse(&mut refused, customer, TradeRefusal::NotShopping);
            continue;
        };
        let Some(def) = market.items.get(intent.item) else {
            refuse(&mut refused, customer, TradeRefusal::NotCarried);
            continue;
        };
        let each = sell_price(trade_value(def, market.identified(def)), shopping.depth);
        // Keys other than Gold Keys are worth 0 in content, so this also keeps the Tower Key.
        if each == 0 {
            refuse(&mut refused, customer, TradeRefusal::Worthless);
            continue;
        }
        let sold = intent.amount > 0
            && slot_holding(&inventory, intent.slot, intent.item)
                .is_some_and(|slot| take_from_slot(&mut inventory, slot, intent.amount));
        if !sold {
            refuse(&mut refused, customer, TradeRefusal::NotCarried);
            continue;
        }
        let total = each.saturating_mul(intent.amount);
        gold.0 = gold.0.saturating_add(total);
        traded.write(Traded {
            customer,
            shop: shopping.shop,
            trade: Trade::Sold,
            item: def.id,
            amount: intent.amount,
            gold: total,
        });
    }
}

/// `IdentifyIntent` → take the fee and send `PotionIdentified` (the effects module records it
/// in `RunState`, which renames the potion everywhere).
pub(super) fn handle_identifies(
    mut intents: MessageReader<IdentifyIntent>,
    market: Market,
    mut customers: Query<(&Shopping, &mut Gold, &Inventory)>,
    mut identified: MessageWriter<PotionIdentified>,
    mut traded: MessageWriter<Traded>,
    mut refused: MessageWriter<TradeRefused>,
) {
    // Effects records `PotionIdentified` later this frame: without this, two clicks in one
    // frame would pay twice for the same potion.
    let mut paid_this_frame: HashSet<ItemId> = HashSet::new();
    for intent in intents.read() {
        let customer = intent.customer;
        let Ok((shopping, mut gold, inventory)) = customers.get_mut(customer) else {
            refuse(&mut refused, customer, TradeRefusal::NotShopping);
            continue;
        };
        if !market
            .shops
            .get(shopping.shop)
            .is_some_and(|s| s.identifies)
        {
            refuse(&mut refused, customer, TradeRefusal::NoIdentifying);
            continue;
        }
        let Some(def) = market.items.get(intent.potion) else {
            refuse(&mut refused, customer, TradeRefusal::NotCarried);
            continue;
        };
        if !matches!(def.kind, ItemKind::Potion(_)) {
            refuse(&mut refused, customer, TradeRefusal::NotAPotion);
            continue;
        }
        if market.identified(def) || paid_this_frame.contains(&def.id) {
            refuse(&mut refused, customer, TradeRefusal::AlreadyIdentified);
            continue;
        }
        if !inventory.has(def.id, 1) {
            refuse(&mut refused, customer, TradeRefusal::NotCarried);
            continue;
        }
        let fee = identify_fee(shopping.depth);
        if gold.0 < fee {
            refuse(
                &mut refused,
                customer,
                TradeRefusal::NotEnoughGold { price: fee },
            );
            continue;
        }

        gold.0 -= fee;
        paid_this_frame.insert(def.id);
        identified.write(PotionIdentified { potion: def.id });
        traded.write(Traded {
            customer,
            shop: shopping.shop,
            trade: Trade::Identified,
            item: def.id,
            amount: 1,
            gold: fee,
        });
    }
}
