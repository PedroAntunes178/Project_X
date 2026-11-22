//! Real-time combat: basic attacks (sword arcs, staff projectiles), damage, death, and the
//! ability framework (casting inscribed spells with cooldowns).
//!
//! ## How a basic attack flows
//! ```text
//! AttackIntent ──> AttackOrder ──(out of range)──> MoveToIntent (walk closer)
//!                      │
//!                      └─(in range, cooldown ready)──> AttackStarted + Windup
//!                                                          │ windup_secs later
//!                                     melee: arc check ────┤
//!                              projectile: spawn Projectile┘──(flies, hits first valid target)
//!                                                          │
//!                                                  DamageRequested
//!                                                          │ armor, Toughness, passives
//!                                         Health ↓, DamageDealt, StatXpGained
//!                                                          │ Health ≤ 0
//!                                     EntityDied, then despawn (players: RunEnded)
//! ```
//!
//! ## How an ability flows
//! `UseAbilityIntent` → look up the inscription in the equipped weapon/armor slot → check that
//! the item is active (`ActiveGear`), the ability's requirements are met *right now* and the
//! slot's cooldown is ready → `Casting` (+ `AttackStarted` for the animation) → when the cast
//! finishes, write [`AbilityCast`]. Spell behaviours are systems that read `AbilityCast` and act
//! when `behavior` is their name (see `spells.rs`; task 10 adds more the same way).
//!
//! ## Clocks
//! Everything here is gameplay, so it runs in `FixedUpdate` (cooldowns and windups count fixed
//! time) and only while `PauseState::Running`. The systems run in a fixed order (a chain), so
//! an attack that starts in one tick can never be resolved before the intent that caused it.
//!
//! ## Things other modules may use
//! - [`DamageRequested`]: deal damage through combat's pipeline (armor, Toughness, passives,
//!   `DamageDealt`, death). Spells and thrown items should use it instead of touching `Health`.
//! - [`AbilityCast`]: react to a finished cast by behaviour name.
//! - [`AbilityCooldowns`] and the pure functions in [`abilities`] (e.g. `slot_availability`)
//!   for the UI: which slots are ready, cooling down or greyed out.
//! - The pure rules in [`rules`] (`can_hurt`, `mitigated_damage`...).
//!
//! These types are defined here for now; they are proposed for `core` in the task-6 summary.

pub mod abilities;
mod attack;
mod health;
mod projectile;
pub mod rules;
mod spells;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use crate::core::components::Faction;
use crate::core::messages::DamageKind;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, PauseState};
use crate::core::stats::Stat;

pub use abilities::{AbilityCast, AbilityCooldowns, Casting, SlotAvailability};
pub use attack::{AttackCooldown, AttackOrder, Windup};
pub use health::{Dead, LastAttacker};
pub use projectile::Projectile;

/// Deal `amount` damage to `target` through combat's damage pipeline.
///
/// `amount` is the damage *before* the target's defences (armor, Toughness, passives), but
/// after everything on the attacker's side (stats, statuses, crits). Combat then lowers
/// `Health`, writes `DamageDealt` and, at 0 health, `EntityDied`.
///
/// The sender is responsible for checking factions first (see `rules::can_hurt`).
#[derive(Message, Debug, Clone, Copy)]
pub struct DamageRequested {
    pub source: Option<Entity>,
    pub target: Entity,
    pub amount: f32,
    pub kind: DamageKind,
    /// Stat the *source* trains by landing this hit, if it's a player (Strength for melee,
    /// Dexterity for projectiles). Abilities train Magic when cast instead, so they use `None`.
    pub trains: Option<Stat>,
}

/// Every combat system runs in this set (in `FixedUpdate`), so other modules can order
/// against it, e.g. `.before(CombatSystems)` to apply statuses before attacks are checked.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CombatSystems;

/// The random stream combat uses for crits and aim spread. Seeded from the run's `RunRng`
/// when a run starts, so a replayed seed gets the same rolls for the same actions.
#[derive(Resource, Debug)]
pub struct CombatRng(pub ChaCha8Rng);

impl Default for CombatRng {
    fn default() -> Self {
        Self(ChaCha8Rng::seed_from_u64(0))
    }
}

/// Re-seeds `CombatRng` from the run seed at the start of each run.
fn seed_combat_rng(run_rng: Option<Res<RunRng>>, mut rng: ResMut<CombatRng>) {
    if let Some(run_rng) = run_rng {
        rng.0 = run_rng.fork("combat");
    }
}

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DamageRequested>()
            .add_message::<AbilityCast>()
            .init_resource::<CombatRng>()
            .add_systems(OnEnter(AppState::InRun), seed_combat_rng)
            .add_systems(
                FixedUpdate,
                (
                    // 1. Orders and timers.
                    abilities::add_ability_cooldowns,
                    attack::track_orders,
                    attack::tick_cooldowns,
                    abilities::tick_ability_cooldowns,
                    // 2. Start new actions: abilities first, so a cast can interrupt a windup.
                    abilities::start_casts,
                    attack::pursue_and_attack,
                    // 3. Finish actions whose windup is over.
                    attack::resolve_windups,
                    abilities::finish_casts,
                    // 4. Spell behaviours react to finished casts.
                    (spells::power_strike, spells::arcane_bolt),
                    // 5. Projectiles fly (including ones spawned this tick).
                    projectile::move_projectiles,
                    // 6. Damage, then death.
                    health::apply_damage,
                    health::handle_deaths,
                )
                    .chain()
                    .in_set(CombatSystems)
                    .run_if(in_state(PauseState::Running)),
            );
    }
}

/// The faction of something that may lack a `Faction` component. Without one it counts as
/// `Neutral`: it can neither hurt nor be hurt.
pub(crate) fn faction_or_neutral(faction: Option<&Faction>) -> Faction {
    faction.copied().unwrap_or(Faction::Neutral)
}

#[cfg(test)]
mod tests;
