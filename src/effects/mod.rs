//! Status effects and consumables: buffs/debuffs, drinking, eating, throwing, coating weapons,
//! tools with a channel time, and potion identification.
//!
//! | Message in          | What happens                                                         |
//! |---------------------|----------------------------------------------------------------------|
//! | `ApplyStatus`       | status added to the target's `StatusEffects`, or refreshed           |
//! | `UseItemIntent`     | potion drunk / food eaten / special item used, or a tool channel starts |
//! | `ThrowItemIntent`   | a potion flies in an arc and splashes everything near where it lands |
//! | `CoatWeaponIntent`  | the potion's `coating` effects go on the user (e.g. Poisoned Blade)  |
//! | `DamageDealt`       | `Attack` hits trigger on-hit statuses; any damage interrupts channels |
//! | `PotionIdentified`  | recorded in `RunState::potions` (whoever sent it)                     |
//!
//! Messages out: `ItemConsumed` (inventory removes the item), `PotionIdentified`, `DamageDealt`
//! (kind `Status` for damage over time, `Thrown` for splashes), `EntityDied` (when *our* damage
//! kills), `StatXpGained` (Dexterity, from throws that hit something), `TravelRequested`
//! (Returning Feather), and this module's own `RevealFloorRequested`,
//! `RecallPastLifeRequested`, `ItemUseRefused` and `ChannelInterrupted`.
//!
//! Every gameplay tick it also writes `Stats::status` from the active `StatBoost` statuses.
//!
//! Other modules ask about statuses with the pure functions in `rules` (re-exported here):
//! `is_immobilized`, `move_speed_multiplier`, `damage_multiplier`, `stat_bonuses`.
//!
//! - `rules`: pure functions (stacking, pulses, multipliers, throw arcs).
//! - `apply`: `EffectApplier`, which carries out an `Effect` on a target.
//! - `statuses`: systems for status timers, damage/heal over time, on-hit statuses, stat boosts.
//! - `consumables`: systems for using, throwing and coating with items, and tool channels.
//! - `visuals`: placeholder status indicators and potion splashes.

pub mod apply;
mod consumables;
pub mod rules;
mod statuses;
mod visuals;

use bevy::prelude::*;

use crate::core::ids::{ItemId, StatusId};
use crate::core::states::{AppState, PauseState};

pub use apply::{EffectApplier, ReturnBlocked, return_destination};
pub use rules::{
    damage_multiplier, is_immobilized, move_speed_multiplier, stat_bonus, stat_bonuses,
};

// ---------------------------------------------------------------------------------------------
// Messages. Defined here for now; proposed for `core/messages.rs` so the map, persistence and
// UI modules can use them without depending on this module.
// ---------------------------------------------------------------------------------------------

/// Reveal the whole current floor on the map, secret entrances included (Cartographer's Scroll).
/// The `map` module handles it.
#[derive(Message, Debug, Clone, Copy)]
pub struct RevealFloorRequested {
    /// Who read the scroll.
    pub requester: Entity,
}

/// Recover part of the past life's XP (Past Knowledge Orb). Handled in Phase 2
/// (see `docs/design/past-life.md`).
#[derive(Message, Debug, Clone, Copy)]
pub struct RecallPastLifeRequested {
    pub entity: Entity,
}

/// Why an item couldn't be used, thrown or used as a coating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseRefusal {
    /// Not in the user's inventory (or all of them are already being used this tick).
    NotCarried,
    /// No such item in the registry.
    UnknownItem,
    /// This kind of item can't be used this way (e.g. drinking a sword, throwing food).
    WrongKind,
    /// The potion has no `coating` effects.
    NoCoating,
    /// Frozen or stunned: can't act.
    Immobilized,
    /// Already channeling a tool.
    Busy,
    /// Returning Feather: no city to go to, or on a boss floor.
    CantReturn(ReturnBlocked),
}

/// An intent was refused. The UI can show a short message ("You can't use that here").
#[derive(Message, Debug, Clone, Copy)]
pub struct ItemUseRefused {
    pub user: Entity,
    pub item: ItemId,
    pub reason: UseRefusal,
}

/// A tool's channel was interrupted (damage, frozen). The item was *not* used up.
#[derive(Message, Debug, Clone, Copy)]
pub struct ChannelInterrupted {
    pub user: Entity,
    pub item: ItemId,
}

// ---------------------------------------------------------------------------------------------
// Components.
// ---------------------------------------------------------------------------------------------

/// The entity is using a tool (Returning Feather, Cartographer's Scroll). When `remaining_secs`
/// reaches 0 the tool's effects happen and the item is used up; taking damage or being frozen
/// first cancels it (the item is kept). The UI can draw a progress bar from `progress()`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Channeling {
    pub item: ItemId,
    pub total_secs: f32,
    pub remaining_secs: f32,
}

impl Channeling {
    /// 0.0 when started, 1.0 when done.
    pub fn progress(&self) -> f32 {
        if self.total_secs <= 0.0 {
            return 1.0;
        }
        (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }
}

/// A potion in flight. Moves along an arc from `start` to `end`; shatters on arrival.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct ThrownPotion {
    pub item: ItemId,
    pub thrower: Entity,
    pub start: Vec3,
    pub end: Vec3,
    /// Height of the arc above the straight line at mid-flight.
    pub peak: f32,
    pub elapsed_secs: f32,
    pub flight_secs: f32,
}

/// A small marker floating above an entity while it has `status` (placeholder for tints and
/// particles). Child entity of the affected entity, managed by `visuals`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct StatusIndicator {
    pub status: StatusId,
}

/// The puddle left for a moment where a potion shattered.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct PotionSplash {
    pub radius: f32,
    pub age_secs: f32,
}

/// The effects module's gameplay systems (in `FixedUpdate`), so other modules can order theirs
/// against them, e.g. movement `.after(EffectsSystems)` to see this tick's freezes.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EffectsSystems;

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<RevealFloorRequested>()
            .add_message::<RecallPastLifeRequested>()
            .add_message::<ItemUseRefused>()
            .add_message::<ChannelInterrupted>()
            .register_type::<Channeling>()
            .register_type::<ThrownPotion>()
            .register_type::<StatusIndicator>()
            .register_type::<PotionSplash>()
            // Two clocks (see CLAUDE.md): status timers, damage over time, flying potions and
            // channels depend on time, so they run in `FixedUpdate` and stop while paused/frozen.
            .configure_sets(
                FixedUpdate,
                EffectsSystems.run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                FixedUpdate,
                (
                    statuses::add_status_components,
                    consumables::use_items,
                    consumables::coat_weapons,
                    consumables::throw_items,
                    consumables::fly_thrown_potions,
                    consumables::interrupt_channels,
                    consumables::finish_channels,
                    statuses::apply_on_hit_statuses,
                    // After everything above that may have requested a status this tick.
                    statuses::apply_status_requests,
                    statuses::tick_statuses,
                    statuses::sync_stat_boosts,
                )
                    // One after another, so e.g. a potion drunk this tick has its status
                    // applied (and its strength bonus counted) in the same tick.
                    .chain()
                    .in_set(EffectsSystems),
            )
            // Bookkeeping and visuals: every frame during a run (identification also works
            // while a window freezes the game, e.g. paying a merchant to identify).
            .add_systems(
                Update,
                (
                    statuses::record_identified_potions,
                    visuals::sync_status_indicators,
                    visuals::fade_splashes,
                )
                    .run_if(in_state(AppState::InRun)),
            );
    }
}

#[cfg(test)]
mod tests;
