//! The shop window: what the shop sells, what it would pay for your things, and (at the
//! merchant) paid potion identification.
//!
//! Like the other windows, it only *shows* data and *sends intents* (`BuyIntent`, `SellIntent`,
//! `IdentifyIntent`); the systems in `trade.rs` decide what happens, and their answers
//! (`Traded`, `TradeRefused`) come back as the line at the bottom of the window.
//!
//! ## How the buttons work
//! Each button is Bevy's headless `Button` widget (from `bevy_ui_widgets`): it turns a completed
//! click into an `Activate` *event*. An *observer* (`on_shop_button`, registered with
//! `app.add_observer`) runs right away for every `Activate` and looks at our [`ShopButton`]
//! component to know what the button means. Buttons from other modules don't have it and are
//! ignored.
//!
//! The window carries `ModalWindow`, so single-player freezes while it is open, and Esc (handled
//! by the UI module) closes it like any other window.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};

use super::api::{
    BuyIntent, IdentifyIntent, SellIntent, ShopDef, Shopping, Trade, TradeRefused, Traded,
    buy_price, identify_fee, sell_price, trade_value,
};
use super::trade::ShopStocks;
use crate::core::components::ModalWindow;
use crate::core::ids::ItemId;
use crate::core::items::{BottleShape, Gold, Inventory, InventorySlot, ItemDef, ItemKind};
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};
use crate::ui::api::theme::{
    BAD, BORDER, BUTTON, BUTTON_HOVER, DIM, GOLD, GOOD, PANEL, PANEL_INNER, TEXT, TEXT_DISABLED,
    WINDOW_Z,
};
use crate::ui::api::{item_display_color, item_display_name, theme};

/// Pixels per mouse-wheel notch when scrolling the window.
const SCROLL_LINE: f32 = 32.0;

// ------------------------------------------------------------------------------ components

/// What a shop button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopAction {
    Buy(ItemId),
    Sell {
        slot: usize,
        item: ItemId,
        amount: u32,
    },
    Identify(ItemId),
    Close,
}

/// A button in a shop window.
#[derive(Component, Debug, Clone, Copy)]
pub struct ShopButton {
    pub window: Entity,
    pub action: ShopAction,
}

/// Root of an open shop window. The shop itself is in the customer's `Shopping`.
#[derive(Component, Debug)]
pub struct ShopWindow {
    pub customer: Entity,
    /// The scrolling panel whose children are rebuilt.
    content: Entity,
    /// The answer to the last action (shown at the bottom).
    message: Option<(String, Color)>,
    dirty: bool,
}

/// The scrolling panel inside a shop window.
#[derive(Component, Debug)]
pub struct ShopScroll;

/// Opens an (empty) shop window for `customer`; `refresh_shop_windows` fills it this frame.
pub fn spawn_shop_window(commands: &mut Commands, customer: Entity) -> Entity {
    let content = commands
        .spawn((
            Node {
                width: px(680),
                max_width: percent(96),
                max_height: percent(86),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                padding: px(16).all(),
                border: px(2).all(),
                border_radius: BorderRadius::all(px(8)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            ShopScroll,
            // True while the pointer is over the panel (or anything in it): the wheel scrolls it.
            Hovered::default(),
            BackgroundColor(PANEL),
            BorderColor::all(BORDER),
        ))
        .id();
    commands
        .spawn((
            Name::new("Shop window"),
            ModalWindow,
            WINDOW_Z,
            DespawnOnExit(AppState::InRun),
            theme::screen_overlay(DIM),
            ShopWindow {
                customer,
                content,
                message: None,
                dirty: true,
            },
        ))
        .add_child(content)
        .id()
}

// ------------------------------------------------------------------------------ building

/// Everything one rebuild of the window reads.
struct Sheet<'a> {
    window: Entity,
    shop: &'a ShopDef,
    shopping: &'a Shopping,
    message: Option<&'a (String, Color)>,
    gold: u32,
    inventory: &'a Inventory,
    stock: &'a [super::api::StockEntry],
    items: &'a Registry<ItemDef>,
    run: Option<&'a RunState>,
}

impl Sheet<'_> {
    fn identified(&self, def: &ItemDef) -> bool {
        !matches!(def.kind, ItemKind::Potion(_))
            || self.run.is_some_and(|r| r.potions.is_identified(def.id))
    }

    /// The name the player sees, plus the bottle shape for unknown potions (that's how you tell
    /// them apart).
    fn name(&self, def: &ItemDef) -> String {
        let name = item_display_name(def, self.run);
        match (&def.kind, self.run) {
            (ItemKind::Potion(_), Some(run)) if !self.identified(def) => {
                format!(
                    "{name} ({})",
                    bottle_label(run.potions.bottle_shape(def.id))
                )
            }
            _ => name,
        }
    }

    fn buy_price(&self, def: &ItemDef) -> u32 {
        buy_price(
            trade_value(def, self.identified(def)),
            self.shopping.depth,
            self.shop.markup(def.id),
        )
    }

    fn sell_price(&self, def: &ItemDef) -> u32 {
        sell_price(trade_value(def, self.identified(def)), self.shopping.depth)
    }
}

/// "Round bottle"... (the UI module has the same words for its inventory window).
fn bottle_label(shape: BottleShape) -> &'static str {
    match shape {
        BottleShape::Round => "round bottle",
        BottleShape::Tall => "tall bottle",
        BottleShape::Square => "square bottle",
        BottleShape::Flask => "flask",
        BottleShape::Teardrop => "teardrop bottle",
        BottleShape::Squat => "squat bottle",
    }
}

/// "Weapon, tier 1, 2.0 kg": the small line under an item's name.
fn details(def: &ItemDef) -> String {
    let kind = match def.kind {
        ItemKind::Material => "Material",
        ItemKind::Ingredient => "Ingredient",
        ItemKind::Potion(_) => "Potion",
        ItemKind::Food { .. } => "Food",
        ItemKind::Tool { .. } => "Tool",
        ItemKind::Key(_) => "Key",
        ItemKind::Weapon(_) => "Weapon",
        ItemKind::Armor(_) => "Armor",
        ItemKind::Backpack { .. } => "Backpack",
        ItemKind::Rune(_) => "Rune",
        ItemKind::Special { .. } => "Special",
    };
    format!("{kind}, tier {}, {:.1} kg", def.tier, def.weight)
}

fn shop_button(parent: &mut ChildSpawnerCommands, label: impl Into<String>, button: ShopButton) {
    parent.spawn((
        button,
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(8), px(3)),
            border: px(1).all(),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        BorderColor::all(BORDER),
        children![theme::text(label, 13.0, TEXT)],
    ));
}

/// One line of the window: optional potion swatch, name and details on the left, buttons on the
/// right (`buttons` spawns them).
fn item_row(
    panel: &mut ChildSpawnerCommands,
    sheet: &Sheet,
    def: &ItemDef,
    name: String,
    name_color: Color,
    buttons: impl FnOnce(&mut ChildSpawnerCommands),
) {
    panel
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(8),
                padding: UiRect::axes(px(10), px(5)),
                border_radius: BorderRadius::all(px(5)),
                width: percent(100),
                ..default()
            },
            BackgroundColor(PANEL_INNER),
        ))
        .with_children(|line| {
            line.spawn(theme::row(8.0)).with_children(|left| {
                if let Some(color) = item_display_color(def, sheet.run) {
                    left.spawn(theme::swatch(color, 14.0));
                }
                left.spawn(theme::column(1.0)).with_children(|texts| {
                    texts.spawn(theme::text(name, 15.0, name_color));
                    texts.spawn(theme::small(details(def)));
                });
            });
            line.spawn(theme::row(6.0)).with_children(buttons);
        });
}

fn build(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    panel.spawn(theme::title(sheet.shop.name));
    panel.spawn(theme::small(sheet.shop.greeting));
    panel.spawn(theme::text(
        format!("Your gold: {}", sheet.gold),
        16.0,
        GOLD,
    ));

    build_stock(panel, sheet);
    build_sell(panel, sheet);
    if sheet.shop.identifies {
        build_identify(panel, sheet);
    }

    if let Some((message, color)) = sheet.message {
        panel.spawn((
            theme::text(message.clone(), 15.0, *color),
            Node {
                margin: UiRect::top(px(8)),
                ..default()
            },
        ));
    }
    panel.spawn(theme::row(8.0)).with_children(|footer| {
        shop_button(
            footer,
            "Close",
            ShopButton {
                window: sheet.window,
                action: ShopAction::Close,
            },
        );
    });
}

/// "For sale": the shop's stock with a Buy button each.
fn build_stock(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    panel.spawn(theme::heading("For sale"));
    if sheet.stock.is_empty() {
        panel.spawn(theme::small("Sold out. Come back another run."));
        return;
    }
    for entry in sheet.stock {
        let Some(def) = sheet.items.get(entry.item) else {
            continue;
        };
        let price = sheet.buy_price(def);
        let mut name = sheet.name(def);
        if let Some(left) = entry.left {
            name.push_str(&format!("  ({left} left)"));
        }
        let affordable = sheet.gold >= price;
        let color = if affordable { TEXT } else { TEXT_DISABLED };
        item_row(panel, sheet, def, name, color, |buttons| {
            shop_button(
                buttons,
                format!("Buy {price}g"),
                ShopButton {
                    window: sheet.window,
                    action: ShopAction::Buy(def.id),
                },
            );
        });
    }
}

/// "Sell": every bag slot with what the shop pays for it.
fn build_sell(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    panel.spawn(theme::heading("Sell from your bag"));
    if sheet.inventory.slots.is_empty() {
        panel.spawn(theme::small("Your bag is empty."));
        return;
    }
    for (slot, content) in sheet.inventory.slots.iter().enumerate() {
        let (item, amount) = match content {
            InventorySlot::Stack { item, amount } => (*item, *amount),
            InventorySlot::Unique(instance) => (instance.item, 1),
        };
        let Some(def) = sheet.items.get(item) else {
            continue;
        };
        let price = sheet.sell_price(def);
        let mut name = sheet.name(def);
        if amount > 1 {
            name.push_str(&format!(" x{amount}"));
        }
        item_row(panel, sheet, def, name, TEXT, |buttons| {
            if price == 0 {
                buttons.spawn(theme::small("Not wanted"));
                return;
            }
            let sell = |amount| ShopButton {
                window: sheet.window,
                action: ShopAction::Sell { slot, item, amount },
            };
            shop_button(buttons, format!("Sell {price}g"), sell(1));
            if amount > 1 {
                shop_button(
                    buttons,
                    format!("Sell all {}g", price.saturating_mul(amount)),
                    sell(amount),
                );
            }
        });
    }
}

/// "Identify": the unknown potion types in the bag, each once.
fn build_identify(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    panel.spawn(theme::heading("Identify a potion"));
    let fee = identify_fee(sheet.shopping.depth);
    let mut unknown: Vec<&ItemDef> = Vec::new();
    for slot in &sheet.inventory.slots {
        let item = match slot {
            InventorySlot::Stack { item, .. } => *item,
            InventorySlot::Unique(instance) => instance.item,
        };
        if let Some(def) = sheet.items.get(item)
            && matches!(def.kind, ItemKind::Potion(_))
            && !sheet.identified(def)
            && !unknown.iter().any(|d| d.id == def.id)
        {
            unknown.push(def);
        }
    }
    if unknown.is_empty() {
        panel.spawn(theme::small("You carry no unknown potions."));
        return;
    }
    let color = if sheet.gold >= fee {
        TEXT
    } else {
        TEXT_DISABLED
    };
    for def in unknown {
        item_row(panel, sheet, def, sheet.name(def), color, |buttons| {
            shop_button(
                buttons,
                format!("Identify {fee}g"),
                ShopButton {
                    window: sheet.window,
                    action: ShopAction::Identify(def.id),
                },
            );
        });
    }
}

// ------------------------------------------------------------------------------ systems

/// Rebuilds a shop window when it's new, after a trade, or when the customer's bag or gold,
/// the run's identified potions, or the stock changed.
#[allow(clippy::type_complexity)]
pub(super) fn refresh_shop_windows(
    mut commands: Commands,
    mut windows: Query<(Entity, &mut ShopWindow)>,
    customers: Query<(&Shopping, Ref<Inventory>, Ref<Gold>)>,
    shops: Res<Registry<ShopDef>>,
    stocks: Res<ShopStocks>,
    items: Res<Registry<ItemDef>>,
    run: Option<Res<RunState>>,
) {
    let shared_changed = stocks.is_changed() || run.as_ref().is_some_and(|r| r.is_changed());
    for (window, mut shop_window) in &mut windows {
        let Ok((shopping, inventory, gold)) = customers.get(shop_window.customer) else {
            continue; // `close_shops` takes care of it
        };
        let changed = shared_changed || inventory.is_changed() || gold.is_changed();
        if !(shop_window.dirty || changed) {
            continue;
        }
        let Some(shop) = shops.get(shopping.shop) else {
            continue;
        };
        shop_window.dirty = false;
        let sheet = Sheet {
            window,
            shop,
            shopping,
            message: shop_window.message.as_ref(),
            gold: gold.0,
            inventory: &inventory,
            stock: stocks
                .get(shopping.depth, shopping.shop)
                .map_or(&[], Vec::as_slice),
            items: &items,
            run: run.as_deref(),
        };
        commands
            .entity(shop_window.content)
            .despawn_related::<Children>();
        commands
            .entity(shop_window.content)
            .with_children(|panel| build(panel, &sheet));
    }
}

/// Observer: a shop button was clicked. Sends the matching intent (or closes the window).
/// Observers run immediately and can take system parameters.
pub(super) fn on_shop_button(
    activate: On<Activate>,
    mut commands: Commands,
    buttons: Query<&ShopButton>,
    windows: Query<&ShopWindow>,
    mut buy: MessageWriter<BuyIntent>,
    mut sell: MessageWriter<SellIntent>,
    mut identify: MessageWriter<IdentifyIntent>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return; // not one of ours
    };
    let Ok(window) = windows.get(button.window) else {
        return;
    };
    let customer = window.customer;
    match button.action {
        ShopAction::Close => {
            commands.entity(button.window).despawn();
        }
        ShopAction::Buy(item) => {
            buy.write(BuyIntent {
                customer,
                item,
                amount: 1,
            });
        }
        ShopAction::Sell { slot, item, amount } => {
            sell.write(SellIntent {
                customer,
                slot,
                item,
                amount,
            });
        }
        ShopAction::Identify(potion) => {
            identify.write(IdentifyIntent { customer, potion });
        }
    }
}

/// Shows the outcome of the customer's last action at the bottom of their window.
pub(super) fn show_results(
    mut windows: Query<&mut ShopWindow>,
    mut traded: MessageReader<Traded>,
    mut refused: MessageReader<TradeRefused>,
    items: Res<Registry<ItemDef>>,
    run: Option<Res<RunState>>,
) {
    let mut results: Vec<(Entity, String, Color)> = Vec::new();
    for t in traded.read() {
        let Some(def) = items.get(t.item) else {
            continue;
        };
        let name = item_display_name(def, run.as_deref());
        let count = if t.amount > 1 {
            format!(" x{}", t.amount)
        } else {
            String::new()
        };
        let line = match t.trade {
            Trade::Bought => format!("Bought {name}{count} for {} gold.", t.gold),
            Trade::Sold => format!("Sold {name}{count} for {} gold.", t.gold),
            // The run hasn't recorded it yet (effects does, later this frame): use the true name.
            Trade::Identified => format!("\"That's a {}.\" ({} gold)", def.name, t.gold),
        };
        results.push((t.customer, line, GOOD));
    }
    for r in refused.read() {
        results.push((r.customer, r.reason.text(), BAD));
    }
    for (customer, line, color) in results {
        for mut window in windows.iter_mut().filter(|w| w.customer == customer) {
            window.message = Some((line.clone(), color));
            window.dirty = true;
        }
    }
}

/// Shop buttons whose hover state changed this frame.
type HoverChanged = (With<ShopButton>, Changed<Hovered>);

/// Hover highlight for shop buttons.
pub(super) fn button_hover(mut buttons: Query<(&Hovered, &mut BackgroundColor), HoverChanged>) {
    for (hovered, mut background) in &mut buttons {
        background.0 = if hovered.get() { BUTTON_HOVER } else { BUTTON };
    }
}

/// The mouse wheel scrolls the shop panel while the pointer is over it.
pub(super) fn scroll_shop_windows(
    wheel: Option<Res<AccumulatedMouseScroll>>,
    mut panels: Query<(&mut ScrollPosition, &ComputedNode, &Hovered), With<ShopScroll>>,
) {
    let Some(wheel) = wheel else {
        return;
    };
    if wheel.delta.y == 0.0 {
        return;
    }
    let delta = match wheel.unit {
        MouseScrollUnit::Line => -wheel.delta.y * SCROLL_LINE,
        MouseScrollUnit::Pixel => -wheel.delta.y,
    };
    for (mut scroll, node, hovered) in &mut panels {
        if !hovered.get() {
            continue;
        }
        // How far the content reaches past the visible area (in logical pixels).
        let max = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        scroll.y = (scroll.y + delta).clamp(0.0, max);
    }
}
