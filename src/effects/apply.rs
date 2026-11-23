//! `EffectApplier`: the one place where an `Effect` (heal, damage, status, travel...) is carried
//! out on a target. Drinking, eating, throwing, tools and coatings all go through it.
//!
//! ## What is a `SystemParam`?
//! A system's arguments (`Query`, `Res`, `MessageWriter`...) are *system parameters*: Bevy looks
//! at the function signature and hands each one in. `#[derive(SystemParam)]` lets us bundle
//! several of them into one struct with methods. Any system can then take an `EffectApplier`
//! argument and call `applier.apply(...)` without listing seven parameters itself.
//!
//! The lifetimes `'w` (borrowed from the World) and `'s` (borrowed from the system's own state)
//! are required by the derive; you never write them when *using* the param.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::ThrownPotion;
use crate::core::components::Health;
use crate::core::ids::ItemId;
use crate::core::messages::RecallPastLifeRequested;
use crate::core::messages::{ApplyStatus, DamageKind, DamageRequested};
use crate::core::states::RunState;
use crate::core::status::Effect;
use crate::core::tower::FloorKind;
use crate::effects::api::{PotionIdentified, ReturnBlocked};
use crate::map::api::RevealFloorRequested;
use crate::world_gen::api::TravelRequested;

/// Where `Effect::ReturnToCity` would take you from `depth`: the deepest city at or above it.
pub fn return_destination(run: &RunState, depth: u32) -> Result<u32, ReturnBlocked> {
    if run
        .plan
        .floor(depth)
        .is_some_and(|f| f.kind == FloorKind::Boss)
    {
        return Err(ReturnBlocked::BossFloor);
    }
    match run.plan.last_city_at_or_above(depth) {
        None => Err(ReturnBlocked::NoCity),
        Some(city) if city == depth => Err(ReturnBlocked::AlreadyThere),
        Some(city) => Ok(city),
    }
}

/// Bundles everything needed to carry out effects. See the module docs.
#[derive(SystemParam)]
pub struct EffectApplier<'w, 's> {
    /// `Without<ThrownPotion>` promises Bevy this query never touches flying potions, so a
    /// system can also *move* potions (`&mut Transform`) without a borrow conflict.
    targets:
        Query<'w, 's, (&'static mut Health, Option<&'static Transform>), Without<ThrownPotion>>,
    statuses: MessageWriter<'w, ApplyStatus>,
    /// Damage goes through combat's pipeline, which lowers `Health`, writes `DamageDealt` and is
    /// the only place that reports deaths (`EntityDied`).
    damage: MessageWriter<'w, DamageRequested>,
    travel: MessageWriter<'w, TravelRequested>,
    reveal: MessageWriter<'w, RevealFloorRequested>,
    recall: MessageWriter<'w, RecallPastLifeRequested>,
    identified: MessageWriter<'w, PotionIdentified>,
    /// `Option` so the module also works in tests and demos without a run.
    run: Option<ResMut<'w, RunState>>,
}

impl EffectApplier<'_, '_> {
    /// Carries out `effects` on `target`, in order.
    ///
    /// - `source`: who caused it (the thrower, the drinker...). Becomes `DamageDealt::source`,
    ///   `ApplyStatus::source` (and, through combat, `EntityDied::killer`).
    /// - `kind`: how `Effect::Damage` is reported (`Thrown` for splashes, `Status` otherwise).
    ///
    /// Statuses are *requested* with `ApplyStatus` (handled later in the same gameplay tick), so
    /// other modules' statuses and ours go through the same code path.
    pub fn apply(
        &mut self,
        target: Entity,
        effects: &[Effect],
        source: Option<Entity>,
        kind: DamageKind,
    ) {
        for effect in effects {
            match *effect {
                Effect::Heal(amount) => self.heal(target, amount),
                Effect::Damage(amount) => self.damage(target, amount, source, kind),
                Effect::ApplyStatus {
                    status,
                    seconds,
                    potency,
                    charges,
                } => {
                    self.statuses.write(ApplyStatus {
                        target,
                        status,
                        seconds,
                        potency,
                        charges,
                        source,
                    });
                }
                Effect::RevealFloor => {
                    self.reveal
                        .write(RevealFloorRequested { requester: target });
                }
                Effect::ReturnToCity => match self.return_destination() {
                    Ok(depth) => {
                        self.travel.write(TravelRequested { depth });
                    }
                    Err(why) => warn!("{target} can't return to a city: {why:?}"),
                },
                Effect::RecallPastLife => {
                    self.recall
                        .write(RecallPastLifeRequested { entity: target });
                }
            }
        }
    }

    /// Adds health, never above the maximum. The dead stay dead.
    pub fn heal(&mut self, target: Entity, amount: f32) {
        let Ok((mut health, _)) = self.targets.get_mut(target) else {
            return;
        };
        if health.is_dead() || !amount.is_finite() || amount <= 0.0 {
            return;
        }
        health.current = (health.current + amount).min(health.max);
    }

    /// Requests `amount` damage on `target` through combat's damage pipeline
    /// (`DamageRequested`). Combat lowers `Health`, reports `DamageDealt`, and at 0 health is the
    /// one place that writes `EntityDied`. Damage over time (`DamageKind::Status`) ignores
    /// armor; thrown splashes go through the target's defences like any hit.
    pub fn damage(
        &mut self,
        target: Entity,
        amount: f32,
        source: Option<Entity>,
        kind: DamageKind,
    ) {
        let Ok((health, _)) = self.targets.get(target) else {
            return;
        };
        if health.is_dead() || !amount.is_finite() || amount <= 0.0 {
            return;
        }
        self.damage.write(DamageRequested {
            source,
            target,
            amount,
            kind,
            trains: None,
        });
    }

    /// Marks a potion type as identified for this run. Writes `PotionIdentified` only the first
    /// time, so the UI can show "It was a Healing Potion!" once.
    pub fn identify(&mut self, potion: ItemId) {
        let Some(run) = self.run.as_mut() else {
            // No run (a test or demo without one): still tell listeners.
            self.identified.write(PotionIdentified { potion });
            return;
        };
        // `HashSet::insert` returns `true` only if the value wasn't there yet.
        if run.potions.identified.insert(potion) {
            self.identified.write(PotionIdentified { potion });
        }
    }

    /// Whether `potion` is identified in this run (always `false` without a run).
    pub fn is_identified(&self, potion: ItemId) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.potions.is_identified(potion))
    }

    /// Where the Returning Feather would take you right now.
    pub fn return_destination(&self) -> Result<u32, ReturnBlocked> {
        match &self.run {
            Some(run) => return_destination(run, run.depth),
            None => Err(ReturnBlocked::NoCity),
        }
    }
}
