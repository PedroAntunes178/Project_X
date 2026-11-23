//! The merchants module's public face. `OpenShopRequested` is defined ahead of task 14 because
//! the NPCs module (task 13) sends it when the player picks "Trade".
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// Open the shop `shop` for `customer` (a request: the merchants module carries it out).
///
/// `shop` is the NPC's name from `core::grid::npc` (`npc::MERCHANT`, `npc::TAVERN_KEEPER`...):
/// it decides what the shop sells. Sent by the NPCs module when the player picks "Trade".
#[derive(Message, Debug, Clone, Copy)]
pub struct OpenShopRequested {
    pub customer: Entity,
    pub shop: &'static str,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<OpenShopRequested>();
}
