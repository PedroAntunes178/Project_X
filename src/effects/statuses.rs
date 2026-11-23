//! Status systems: adding statuses, ticking timers, damage/heal over time, on-hit statuses and
//! stat boosts. All but `record_identified_potions` run in `FixedUpdate` (see `mod.rs`).

use bevy::prelude::*;

use super::apply::EffectApplier;
use super::rules;
use crate::core::components::Health;
use crate::core::messages::{ApplyStatus, DamageDealt, DamageKind};
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::core::stats::Stats;
use crate::core::status::{ActiveStatus, StatusBehavior, StatusDef, StatusEffects};
use crate::effects::api::PotionIdentified;

/// Query filter: things that can be hurt but don't track statuses yet.
type NeedsStatusEffects = (With<Health>, Without<StatusEffects>);

/// Gives every entity with `Health` a `StatusEffects`, so a freezing splash also works on a
/// monster spawned without one. Spawners may add their own (a loaded save, for example).
///
/// The insert is a *command*: it's applied before the next system in the chain runs, because
/// Bevy adds a sync point (`ApplyDeferred`) between chained systems that use `Commands`.
pub(super) fn add_status_components(
    mut commands: Commands,
    new: Query<Entity, NeedsStatusEffects>,
) {
    for entity in &new {
        commands.entity(entity).insert(StatusEffects::default());
    }
}

/// `ApplyStatus` → add or refresh the status (stacking rules in `rules`).
pub(super) fn apply_status_requests(
    mut requests: MessageReader<ApplyStatus>,
    defs: Res<Registry<StatusDef>>,
    mut bearers: Query<(&mut StatusEffects, Option<&Health>)>,
) {
    for request in requests.read() {
        if !defs.contains(request.status) {
            warn!("ApplyStatus with unknown status {}", request.status);
            continue;
        }
        let Ok((mut statuses, health)) = bearers.get_mut(request.target) else {
            // Despawned, or something without health and statuses (a chest, a wall...).
            continue;
        };
        if health.is_some_and(Health::is_dead) {
            continue;
        }
        rules::add_or_refresh(
            &mut statuses,
            ActiveStatus {
                status: request.status,
                remaining_secs: request.seconds,
                potency: request.potency,
                charges: request.charges,
            },
        );
    }
}

/// Weapon hits (`DamageKind::Attack`) from someone with an `OnHitApply` status (Poisoned Blade)
/// apply that status to the target and use up one charge.
pub(super) fn apply_on_hit_statuses(
    mut hits: MessageReader<DamageDealt>,
    defs: Res<Registry<StatusDef>>,
    mut bearers: Query<&mut StatusEffects>,
    mut requests: MessageWriter<ApplyStatus>,
) {
    for hit in hits.read() {
        let Some(attacker) = hit.source else { continue };
        if hit.kind != DamageKind::Attack {
            continue;
        }
        let Ok(mut statuses) = bearers.get_mut(attacker) else {
            continue;
        };
        for active in statuses.active.iter_mut() {
            let Some(def) = defs.get(active.status) else {
                continue;
            };
            let StatusBehavior::OnHitApply {
                status,
                seconds,
                potency,
            } = def.behavior
            else {
                continue;
            };
            if active.charges == Some(0) || active.remaining_secs <= 0.0 {
                continue;
            }
            requests.write(ApplyStatus {
                target: hit.target,
                status,
                seconds,
                potency,
                charges: None,
                source: Some(attacker),
            });
            // `Option::as_mut` gives `Option<&mut u32>`: we change the number inside, if any.
            if let Some(charges) = active.charges.as_mut() {
                *charges -= 1;
            }
        }
    }
}

/// Counts every status down, deals damage / healing over time in once-per-second pulses, and
/// removes statuses whose time or charges ran out.
///
/// In `FixedUpdate`, `Res<Time>` is the fixed clock: `delta_secs()` is always one gameplay tick.
pub(super) fn tick_statuses(
    time: Res<Time>,
    defs: Res<Registry<StatusDef>>,
    mut bearers: Query<(Entity, &mut StatusEffects)>,
    mut applier: EffectApplier,
) {
    let dt = time.delta_secs();
    for (entity, mut statuses) in &mut bearers {
        if statuses.active.is_empty() {
            continue;
        }
        for active in statuses.active.iter_mut() {
            let before = active.remaining_secs;
            active.remaining_secs -= dt;
            let pulses = rules::pulses_between(before, active.remaining_secs);
            if pulses == 0 {
                continue;
            }
            let amount = active.potency * pulses as f32;
            match defs.get(active.status).map(|def| def.behavior) {
                Some(StatusBehavior::DamageOverTime) => {
                    // The status doesn't remember who caused it, so DoT kills have no killer.
                    applier.damage(entity, amount, None, DamageKind::Status);
                }
                Some(StatusBehavior::HealOverTime) => applier.heal(entity, amount),
                _ => {}
            }
        }
        // `retain` keeps the elements for which the closure returns `true`.
        statuses.active.retain(|active| !rules::is_expired(active));
    }
}

/// Writes `Stats::status` from the active `StatBoost` statuses, so effective stats (and
/// requirements checked against them) include potion and food bonuses.
pub(super) fn sync_stat_boosts(
    defs: Res<Registry<StatusDef>>,
    mut characters: Query<(&StatusEffects, &mut Stats)>,
) {
    for (statuses, mut stats) in &mut characters {
        let bonuses = rules::stat_bonuses(statuses, &defs);
        // Only write when something changed: writing through `Mut` marks `Stats` as changed,
        // which would wake up every `Changed<Stats>` system each tick for nothing.
        if stats.status != bonuses {
            stats.status = bonuses;
        }
    }
}

/// Every `PotionIdentified` (ours, or a merchant's paid identification, or crafting's brewing)
/// ends up in `RunState::potions`, so senders only need to send the message.
pub(super) fn record_identified_potions(
    mut identified: MessageReader<PotionIdentified>,
    run: Option<ResMut<RunState>>,
) {
    let Some(mut run) = run else {
        identified.clear();
        return;
    };
    for message in identified.read() {
        // Check first so we don't mark `RunState` as changed when nothing is new.
        if !run.potions.is_identified(message.potion) {
            run.potions.identified.insert(message.potion);
        }
    }
}
