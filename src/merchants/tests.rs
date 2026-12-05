//! Tests for merchants: the pure rules first (prices, stock), then trading in a headless app.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use super::api::*;
use super::shops::{MERCHANT_SHOP, RUNE_INK_MARKUP, TAVERN_SHOP};
use super::{MerchantsPlugin, ShopStocks, ShopWindow};
use crate::content::BaseContentPlugin;
use crate::content::food::{HEARTY_STEW, SUNBERRY_TART};
use crate::content::items::{
    FIRE_POTION, GOLD_KEY, HEALING_POTION, RUNE_INK, SPOILED_BREW, SWORD_ITEM, TOWER_KEY,
};
use crate::core::CorePlugin;
use crate::core::components::{Dead, ModalWindow, Player};
use crate::core::difficulty::{IDENTIFY_FEE_VALUE, UNKNOWN_POTION_VALUE};
use crate::core::difficulty::{loot_tier, price};
use crate::core::grid::npc;
use crate::core::ids::ItemId;
use crate::core::items::{
    Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind,
};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::core::stats::Stats;
use crate::effects::api::PotionIdentified;
use crate::inventory::InventoryPlugin;

// ---------------------------------------------------------------- helpers

/// The base game's items, without an app.
fn item_registry() -> Registry<ItemDef> {
    let mut app = App::new();
    app.add_plugins(BaseContentPlugin);
    app.world_mut()
        .remove_resource::<Registry<ItemDef>>()
        .unwrap()
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            InventoryPlugin,
            MerchantsPlugin,
        ))
        .insert_state(AppState::InRun)
        // Each update advances time by more than one fixed step, so Bevy clears old messages
        // every frame (see `messages`).
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )));
    app.update(); // Startup: core rolls the run (RunState, RunRng)
    app.insert_resource(RunRng::new(7));
    app.world_mut().resource_mut::<RunState>().depth = 5;
    app
}

fn spawn_player(app: &mut App, items: &[(ItemId, u32)], gold: u32) -> Entity {
    let slots = items
        .iter()
        .map(|&(item, amount)| InventorySlot::Stack { item, amount })
        .collect();
    let player = app
        .world_mut()
        .spawn((
            Player,
            Transform::default(),
            Inventory { slots },
            Equipment::default(),
            Gold(gold),
            // Strength 10: enough carrying capacity for what the tests buy.
            Stats::new([10; 5]),
        ))
        .id();
    app.update(); // the inventory module adds its components
    player
}

fn messages<M: Message + Clone>(app: &App) -> Vec<M> {
    app.world()
        .resource::<Messages<M>>()
        .iter_current_update_messages()
        .cloned()
        .collect()
}

/// Forgets the facts of earlier frames, so `messages` only sees what the next update writes.
///
/// Usually Bevy does this itself after each fixed step, but an open shop window freezes
/// single-player time (`ModalWindow`): no fixed step runs, so old messages stay readable.
/// (Systems never see a message twice either way: each `MessageReader` remembers where it is.)
fn forget_facts(app: &mut App) {
    let world = app.world_mut();
    world.resource_mut::<Messages<Traded>>().clear();
    world.resource_mut::<Messages<TradeRefused>>().clear();
    world.resource_mut::<Messages<PotionIdentified>>().clear();
}

fn send<M: Message>(app: &mut App, message: M) {
    forget_facts(app);
    app.world_mut().write_message(message);
    app.update();
}

fn open(app: &mut App, customer: Entity, shop: &'static str) {
    send(app, OpenShopRequested { customer, shop });
}

fn gold(app: &App, entity: Entity) -> u32 {
    app.world().get::<Gold>(entity).unwrap().0
}

fn count(app: &App, entity: Entity, item: ItemId) -> u32 {
    app.world().get::<Inventory>(entity).unwrap().count(item)
}

fn stock(app: &App, shop: &'static str) -> Vec<StockEntry> {
    app.world()
        .resource::<ShopStocks>()
        .get(5, shop)
        .cloned()
        .unwrap_or_default()
}

fn refusals(app: &App) -> Vec<TradeRefusal> {
    messages::<TradeRefused>(app)
        .iter()
        .map(|r| r.reason)
        .collect()
}

fn identify(app: &mut App, potion: ItemId) {
    app.world_mut()
        .resource_mut::<RunState>()
        .potions
        .identified
        .insert(potion);
}

// ---------------------------------------------------------------- prices

#[test]
fn prices_follow_depth_and_selling_pays_a_fraction() {
    // Buying costs `difficulty::price`, rounded; a markup multiplies it.
    assert_eq!(buy_price(100, 5, 1.0), price(100, 5));
    assert_eq!(buy_price(100, 5, 1.0), 140);
    assert_eq!(buy_price(15, 5, RUNE_INK_MARKUP), 32); // 21 * 1.5 = 31.5
    assert!(buy_price(100, 15, 1.0) > buy_price(100, 5, 1.0));
    // Never free.
    assert_eq!(buy_price(0, 0, 1.0), 1);

    // Selling: 40% of the price, rounded down, at least 1; worthless stays worthless.
    assert_eq!(sell_price(100, 5), 56);
    assert_eq!(sell_price(1, 0), 1);
    assert_eq!(sell_price(0, 5), 0);
    for value in [1, 3, 25, 40, 90, 120] {
        for depth in [0, 5, 15, 25] {
            assert!(
                sell_price(value, depth) < buy_price(value, depth, 1.0) || value == 1,
                "buying {value} at {depth} and selling it back must lose gold"
            );
        }
    }

    // Identifying costs more the deeper you are.
    assert_eq!(identify_fee(0), IDENTIFY_FEE_VALUE);
    assert!(identify_fee(15) > identify_fee(5));
}

#[test]
fn unknown_potions_all_cost_the_same() {
    let items = item_registry();
    let healing = items.get(HEALING_POTION).unwrap();
    let fire = items.get(FIRE_POTION).unwrap();
    assert_ne!(healing.value, fire.value);
    assert_eq!(trade_value(healing, false), UNKNOWN_POTION_VALUE);
    assert_eq!(trade_value(fire, false), UNKNOWN_POTION_VALUE);
    assert_eq!(trade_value(healing, true), healing.value);
    // `identified` only matters for potions.
    let sword = items.get(SWORD_ITEM).unwrap();
    assert_eq!(trade_value(sword, false), sword.value);
}

// ---------------------------------------------------------------- stock

#[test]
fn the_same_seed_gives_the_same_stock() {
    let items = item_registry();
    let roll =
        |seed: u64, depth: u32| roll_stock(&MERCHANT_SHOP, &items, &RunRng::new(seed), depth);
    assert_eq!(roll(42, 5), roll(42, 5));
    assert_eq!(roll(42, 15), roll(42, 15));
    // Other seeds give other stock (at least one of these differs).
    assert!((43..48).any(|seed| roll(seed, 5) != roll(42, 5)));
}

#[test]
fn merchant_stock_has_basics_and_wares_within_the_floor_tier() {
    let items = item_registry();
    for seed in 0..20 {
        for depth in [0, 5, 15] {
            let stock = roll_stock(&MERCHANT_SHOP, &items, &RunRng::new(seed), depth);
            // Basics first, never running out.
            assert_eq!(
                stock[0],
                StockEntry {
                    item: RUNE_INK,
                    left: None
                }
            );
            assert_eq!(
                stock[1],
                StockEntry {
                    item: HEALING_POTION,
                    left: None
                }
            );
            let wares = &stock[2..];
            assert_eq!(wares.len(), MERCHANT_SHOP.picks as usize, "seed {seed}");
            for entry in wares {
                let def = items.get(entry.item).unwrap();
                assert!(def.tier <= loot_tier(depth), "{} at depth {depth}", def.id);
                assert!(def.value > 0);
                assert_ne!(def.id, SPOILED_BREW);
                assert!(!matches!(def.kind, ItemKind::Key(_)) || def.id == GOLD_KEY);
                let left = entry.left.unwrap();
                assert!((1..=3).contains(&left));
                if def.max_stack == 1 {
                    assert_eq!(left, 1);
                }
                // Each ware once.
                assert_eq!(wares.iter().filter(|e| e.item == def.id).count(), 1);
            }
        }
    }
}

#[test]
fn the_tavern_sells_every_dish_and_nothing_else() {
    let items = item_registry();
    let stock = roll_stock(&TAVERN_SHOP, &items, &RunRng::new(1), 5);
    let dishes: Vec<ItemId> = stock.iter().map(|e| e.item).collect();
    assert!(dishes.contains(&SUNBERRY_TART) && dishes.contains(&HEARTY_STEW));
    for entry in &stock {
        assert!(matches!(
            items.get(entry.item).unwrap().kind,
            ItemKind::Food { .. }
        ));
        assert_eq!(entry.left, None);
    }
}

// ---------------------------------------------------------------- opening

#[test]
fn trade_opens_a_modal_window_and_marks_the_customer() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 100);
    open(&mut app, player, npc::MERCHANT);

    let shopping = *app.world().get::<Shopping>(player).unwrap();
    assert_eq!((shopping.shop, shopping.depth), (npc::MERCHANT, 5));
    assert!(app.world().get::<ModalWindow>(shopping.window).is_some());
    assert!(app.world().get::<ShopWindow>(shopping.window).is_some());
    // The customer's window: in co-op only their device drives it.
    assert_eq!(
        app.world()
            .get::<crate::core::party::WindowOwner>(shopping.window)
            .map(|owner| owner.0),
        Some(player)
    );
    // The stock is the seeded roll.
    let items = app.world().resource::<Registry<ItemDef>>();
    let expected = roll_stock(&MERCHANT_SHOP, items, &RunRng::new(7), 5);
    assert_eq!(stock(&app, npc::MERCHANT), expected);

    // Opening again replaces the window instead of stacking a second one.
    open(&mut app, player, npc::MERCHANT);
    let windows = app
        .world_mut()
        .query::<&ShopWindow>()
        .iter(app.world())
        .count();
    assert_eq!(windows, 1);

    // Closing the window (Esc despawns it) ends the shopping.
    let window = app.world().get::<Shopping>(player).unwrap().window;
    app.world_mut().despawn(window);
    app.update();
    assert!(app.world().get::<Shopping>(player).is_none());

    // NPCs without a shop open nothing.
    open(&mut app, player, npc::HEALER);
    assert!(app.world().get::<Shopping>(player).is_none());
}

#[test]
fn dying_closes_the_shop() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 100);
    open(&mut app, player, npc::TAVERN_KEEPER);
    let window = app.world().get::<Shopping>(player).unwrap().window;
    app.world_mut().entity_mut(player).insert(Dead);
    app.update();
    assert!(app.world().get::<Shopping>(player).is_none());
    assert!(app.world().get_entity(window).is_err());
}

// ---------------------------------------------------------------- buying

#[test]
fn buying_takes_the_price_and_gives_the_item() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 200);
    open(&mut app, player, npc::MERCHANT);

    // Rune Ink: a basic, marked up.
    let ink_price = buy_price(15, 5, RUNE_INK_MARKUP);
    send(
        &mut app,
        BuyIntent {
            customer: player,
            item: RUNE_INK,
            amount: 2,
        },
    );
    assert_eq!(gold(&app, player), 200 - 2 * ink_price);
    assert_eq!(
        count(&app, player, RUNE_INK),
        2,
        "in the bag the same frame"
    );
    let traded = messages::<Traded>(&app);
    assert_eq!(traded.len(), 1);
    assert_eq!(
        (
            traded[0].trade,
            traded[0].item,
            traded[0].amount,
            traded[0].gold
        ),
        (Trade::Bought, RUNE_INK, 2, 2 * ink_price)
    );
    // Basics never run out.
    assert!(stock(&app, npc::MERCHANT).contains(&StockEntry {
        item: RUNE_INK,
        left: None
    }));

    // An unknown Healing Potion costs the unknown-potion price.
    let before = gold(&app, player);
    send(
        &mut app,
        BuyIntent {
            customer: player,
            item: HEALING_POTION,
            amount: 1,
        },
    );
    assert_eq!(
        gold(&app, player),
        before - buy_price(UNKNOWN_POTION_VALUE, 5, 1.0)
    );
    assert_eq!(count(&app, player, HEALING_POTION), 1);
}

#[test]
fn rolled_wares_sell_out() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 10_000);
    open(&mut app, player, npc::MERCHANT);
    let ware = stock(&app, npc::MERCHANT)[2];
    let left = ware.left.unwrap();
    send(
        &mut app,
        BuyIntent {
            customer: player,
            item: ware.item,
            amount: left,
        },
    );
    assert!(refusals(&app).is_empty());
    assert!(
        !stock(&app, npc::MERCHANT)
            .iter()
            .any(|e| e.item == ware.item)
    );
    send(
        &mut app,
        BuyIntent {
            customer: player,
            item: ware.item,
            amount: 1,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::NotInStock]);
    // Gear lands in the empty equipment slot or the bag, either way the customer has it.
    let world = app.world();
    let equipment = world.get::<Equipment>(player).unwrap();
    let equipped = [&equipment.weapon, &equipment.armor, &equipment.backpack]
        .iter()
        .filter(|slot| slot.as_ref().is_some_and(|i| i.item == ware.item))
        .count() as u32;
    assert_eq!(count(&app, player, ware.item) + equipped, left);
}

#[test]
fn buying_without_enough_gold_or_shop_is_refused() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 5);
    let buy_ink = |app: &mut App| {
        send(
            app,
            BuyIntent {
                customer: player,
                item: RUNE_INK,
                amount: 1,
            },
        )
    };

    // No shop open.
    buy_ink(&mut app);
    assert_eq!(refusals(&app), [TradeRefusal::NotShopping]);

    open(&mut app, player, npc::MERCHANT);
    buy_ink(&mut app);
    let price = buy_price(15, 5, RUNE_INK_MARKUP);
    assert_eq!(refusals(&app), [TradeRefusal::NotEnoughGold { price }]);
    // The tavern doesn't sell ink.
    open(&mut app, player, npc::TAVERN_KEEPER);
    buy_ink(&mut app);
    assert_eq!(refusals(&app), [TradeRefusal::NotInStock]);

    assert_eq!(gold(&app, player), 5);
    assert_eq!(count(&app, player, RUNE_INK), 0);
}

#[test]
fn buying_more_than_you_can_carry_is_refused() {
    let mut app = app();
    let player = spawn_player(&mut app, &[], 200);
    let potion_weight = item_registry().get(HEALING_POTION).unwrap().weight;
    assert!(
        potion_weight > 0.0,
        "the test needs an item that weighs something"
    );
    open(&mut app, player, npc::MERCHANT);
    // Already carrying as much as the backpack allows. (Set after opening: the inventory module
    // recomputes the load every frame, after the shop has handled this frame's trades.)
    app.world_mut()
        .entity_mut(player)
        .insert(crate::core::equipment::CarryLoad {
            weight: 100.0,
            capacity: 10.0,
        });
    send(
        &mut app,
        BuyIntent {
            customer: player,
            item: HEALING_POTION,
            amount: 1,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::TooHeavy]);
    assert_eq!(gold(&app, player), 200, "nothing was charged");
}

#[test]
fn two_purchases_in_one_frame_cannot_spend_the_same_gold() {
    let mut app = app();
    let price = buy_price(15, 5, RUNE_INK_MARKUP);
    let player = spawn_player(&mut app, &[], price + 1);
    open(&mut app, player, npc::MERCHANT);
    forget_facts(&mut app);
    for _ in 0..2 {
        app.world_mut().write_message(BuyIntent {
            customer: player,
            item: RUNE_INK,
            amount: 1,
        });
    }
    app.update();
    assert_eq!(gold(&app, player), 1);
    assert_eq!(count(&app, player, RUNE_INK), 1);
    assert_eq!(refusals(&app), [TradeRefusal::NotEnoughGold { price }]);
}

// ---------------------------------------------------------------- selling

#[test]
fn selling_pays_a_fraction_and_removes_the_items() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(RUNE_INK, 5), (GOLD_KEY, 1)], 0);
    open(&mut app, player, npc::TAVERN_KEEPER); // every shop buys

    send(
        &mut app,
        SellIntent {
            customer: player,
            slot: 0,
            item: RUNE_INK,
            amount: 3,
        },
    );
    let each = sell_price(15, 5);
    assert_eq!(each, 8); // 21 * 0.4 = 8.4
    assert_eq!(gold(&app, player), 3 * each);
    assert_eq!(count(&app, player, RUNE_INK), 2);
    let traded = messages::<Traded>(&app);
    assert_eq!((traded[0].trade, traded[0].gold), (Trade::Sold, 3 * each));

    // A stale slot index still finds the item; selling the last one frees the slot.
    send(
        &mut app,
        SellIntent {
            customer: player,
            slot: 7,
            item: GOLD_KEY,
            amount: 1,
        },
    );
    assert_eq!(gold(&app, player), 3 * each + sell_price(50, 5));
    let inventory = app.world().get::<Inventory>(player).unwrap();
    assert_eq!(inventory.slots.len(), 1);

    // More than you have: nothing happens.
    send(
        &mut app,
        SellIntent {
            customer: player,
            slot: 0,
            item: RUNE_INK,
            amount: 3,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::NotCarried]);
    assert_eq!(count(&app, player, RUNE_INK), 2);
}

#[test]
fn worthless_items_and_unknown_potions() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(HEALING_POTION, 2)], 0);
    app.world_mut()
        .get_mut::<Inventory>(player)
        .unwrap()
        .slots
        .push(InventorySlot::Unique(ItemInstance::new(TOWER_KEY)));
    open(&mut app, player, npc::MERCHANT);

    // The Tower Key is worth nothing to a merchant: you keep it.
    send(
        &mut app,
        SellIntent {
            customer: player,
            slot: 1,
            item: TOWER_KEY,
            amount: 1,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::Worthless]);
    assert_eq!(count(&app, player, TOWER_KEY), 1);

    // An unknown potion sells at the unknown price, an identified one at its own.
    let sell_one = |app: &mut App| {
        send(
            app,
            SellIntent {
                customer: player,
                slot: 0,
                item: HEALING_POTION,
                amount: 1,
            },
        )
    };
    sell_one(&mut app);
    let unknown = sell_price(UNKNOWN_POTION_VALUE, 5);
    assert_eq!(gold(&app, player), unknown);
    identify(&mut app, HEALING_POTION);
    sell_one(&mut app);
    assert_eq!(gold(&app, player), unknown + sell_price(25, 5));
}

// ---------------------------------------------------------------- identifying

#[test]
fn paying_the_merchant_identifies_a_potion() {
    let mut app = app();
    let fee = identify_fee(5);
    let player = spawn_player(&mut app, &[(FIRE_POTION, 1)], fee * 2);

    // The tavern keeper doesn't identify.
    open(&mut app, player, npc::TAVERN_KEEPER);
    send(
        &mut app,
        IdentifyIntent {
            customer: player,
            potion: FIRE_POTION,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::NoIdentifying]);

    open(&mut app, player, npc::MERCHANT);
    // Two clicks in one frame pay once.
    forget_facts(&mut app);
    for _ in 0..2 {
        app.world_mut().write_message(IdentifyIntent {
            customer: player,
            potion: FIRE_POTION,
        });
    }
    app.update();
    assert_eq!(gold(&app, player), fee);
    let identified = messages::<PotionIdentified>(&app);
    assert_eq!(identified.len(), 1);
    assert_eq!(identified[0].potion, FIRE_POTION);
    assert_eq!(refusals(&app), [TradeRefusal::AlreadyIdentified]);
    let traded = messages::<Traded>(&app);
    assert_eq!((traded[0].trade, traded[0].gold), (Trade::Identified, fee));
    // The potion stays in the bag.
    assert_eq!(count(&app, player, FIRE_POTION), 1);
}

#[test]
fn identifying_needs_an_unknown_potion_in_the_bag_and_the_fee() {
    let mut app = app();
    let player = spawn_player(&mut app, &[(HEALING_POTION, 1), (RUNE_INK, 1)], 1);
    open(&mut app, player, npc::MERCHANT);
    let cases = [
        (FIRE_POTION, TradeRefusal::NotCarried),
        (RUNE_INK, TradeRefusal::NotAPotion),
        (
            HEALING_POTION,
            TradeRefusal::NotEnoughGold {
                price: identify_fee(5),
            },
        ),
    ];
    for (potion, reason) in cases {
        send(
            &mut app,
            IdentifyIntent {
                customer: player,
                potion,
            },
        );
        assert_eq!(refusals(&app), [reason], "{potion}");
    }
    identify(&mut app, HEALING_POTION);
    send(
        &mut app,
        IdentifyIntent {
            customer: player,
            potion: HEALING_POTION,
        },
    );
    assert_eq!(refusals(&app), [TradeRefusal::AlreadyIdentified]);
    assert!(messages::<PotionIdentified>(&app).is_empty());
    assert_eq!(gold(&app, player), 1);
}

#[test]
fn every_refusal_has_a_text() {
    for reason in [
        TradeRefusal::NotShopping,
        TradeRefusal::NotInStock,
        TradeRefusal::NotEnoughGold { price: 12 },
        TradeRefusal::NotCarried,
        TradeRefusal::Worthless,
        TradeRefusal::NoIdentifying,
        TradeRefusal::NotAPotion,
        TradeRefusal::AlreadyIdentified,
    ] {
        assert!(!reason.text().is_empty());
    }
    assert!(
        TradeRefusal::NotEnoughGold { price: 12 }
            .text()
            .contains("12")
    );
}
