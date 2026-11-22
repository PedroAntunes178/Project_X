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
//! Messages out: `ItemConsumed` (inventory removes the item), `PotionIdentified`,
//! `DamageRequested` (kind `Status` for damage over time, `Thrown` for splashes; combat applies
//! it and reports any death), `StatXpGained` (Dexterity, from throws that hit something), `TravelRequested`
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

pub use apply::{EffectApplier, return_destination};
pub use rules::{
    damage_multiplier, is_immobilized, move_speed_multiplier, stat_bonus, stat_bonuses,
};

// Messages and components other modules use (map, UI, Phase 2) live in `core`; re-exported here.
pub use crate::core::components::Channeling;
pub use crate::core::messages::{
    ChannelInterrupted, ItemUseRefused, RecallPastLifeRequested, ReturnBlocked,
    RevealFloorRequested, UseRefusal,
};

// ---------------------------------------------------------------------------------------------
// Components.
// ---------------------------------------------------------------------------------------------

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
        app.register_type::<Channeling>()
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
