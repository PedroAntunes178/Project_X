//! Merchants and economy: seeded stock, prices by depth, buying, selling, potion identification.
//!
//! - **Shops** are definitions (`api::ShopDef`, the base game's in [`shops`]) keyed by the NPC
//!   who runs them: the merchant sells basics plus a seeded selection of gear, runes, potions
//!   and tools, and identifies potions; the tavern keeper sells food.
//! - **Stock** is rolled the first time a shop opens on a floor, from
//!   `RunRng::for_floor(depth, "shop_<name>")`, so the same seed gives the same stock; what you
//!   buy out stays gone for the run.
//! - **Prices** come from `difficulty::price(value, depth)`; shops pay `difficulty::SELL_FRACTION`
//!   of that.
//!   Unknown potions are all priced the same (`UNKNOWN_POTION_VALUE`) so prices don't give
//!   them away.
//!
//! ```text
//! NPCs ── OpenShopRequested ──> open_shops ──> ShopWindow + Shopping
//! window ─ Buy/Sell/IdentifyIntent ──> handle_* ──> Gold, ItemGained / bag, PotionIdentified
//!                                                └─> Traded / TradeRefused ──> window message
//! ```
//!
//! ## Clocks
//! Trading takes no gameplay time, so everything here is bookkeeping in `Update` (it works while
//! the shop window freezes single-player). Trades run before the inventory's systems, so bought
//! items are in the bag the same frame; the window is rebuilt after them.
//!
//! ## Files
//! - [`api`]: messages, `Shopping`, `ShopDef`, the system set and re-exported formulas.
//! - [`rules`]: pure rules (prices, the stock roll).
//! - [`shops`]: the base game's shops.
//! - `trade`: the systems handling the requests, and the run's `ShopStocks`.
//! - `window`: the shop window.

pub mod api;
pub mod rules;
pub mod shops;
mod trade;
mod window;

#[cfg(test)]
mod tests;

use bevy::prelude::*;

use api::MerchantsSystems;

use crate::core::states::AppState;
use crate::effects;
use crate::inventory::api::InventorySystems;

pub use trade::ShopStocks;
pub use window::{ShopAction, ShopButton, ShopWindow};

pub struct MerchantsPlugin;

impl Plugin for MerchantsPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // We write the effects module's `PotionIdentified`.
        effects::api::register(app);
        shops::register(app);
        app.init_resource::<ShopStocks>()
            .add_systems(OnEnter(AppState::InRun), trade::reset_stocks)
            // Bookkeeping: every frame during a run, also while a window freezes the game.
            .configure_sets(
                Update,
                MerchantsSystems
                    .before(InventorySystems)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                Update,
                (
                    trade::open_shops,
                    trade::handle_buys,
                    trade::handle_sells,
                    trade::handle_identifies,
                )
                    // One after another, so a sale in the same frame as a purchase sees its gold.
                    .chain()
                    .in_set(MerchantsSystems),
            )
            // The window shows the bag after the inventory applied this frame's purchases.
            .add_systems(
                Update,
                (
                    trade::close_shops,
                    window::show_results,
                    window::refresh_shop_windows,
                )
                    .chain()
                    .after(InventorySystems)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(Update, (window::button_hover, window::scroll_shop_windows))
            .add_observer(window::on_shop_button);
    }
}
