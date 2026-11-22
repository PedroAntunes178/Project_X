//! Pure status and throwing rules: no ECS access, no side effects, easy to test.
//!
//! Other modules may call these directly (CLAUDE.md's "pure formula functions" exception), e.g.
//! movement asks `is_immobilized` and multiplies its speed by `move_speed_multiplier`, and combat
//! multiplies its damage by `damage_multiplier`.
//!
//! ## Stacking rules
//! An entity has **at most one entry per status**. Applying a status it already has *refreshes*
//! it instead of adding a second copy:
//! - duration: the longer of the two remaining times;
//! - potency: the stronger of the two;
//! - charges: the larger number (a fresh coating tops your blade back up to 5 hits).
//!
//! So drinking two strength potions in a row doesn't give double Strength, but it does keep the
//! boost going longer. Different statuses with the same behaviour (e.g. Poison and Burning, both
//! damage over time) *do* add up, because they are different entries.

use bevy::math::{Quat, Vec3};

use crate::core::registry::Registry;
use crate::core::stats::Stat;
use crate::core::status::{ActiveStatus, StatusBehavior, StatusDef, StatusEffects};

/// Adds `new` to `statuses`, or refreshes the entry it already has (see the stacking rules above).
///
/// Ignores applications that would do nothing or break the maths: non-finite numbers, a
/// non-positive duration, or zero charges.
pub fn add_or_refresh(statuses: &mut StatusEffects, new: ActiveStatus) {
    if !new.remaining_secs.is_finite()
        || new.remaining_secs <= 0.0
        || !new.potency.is_finite()
        || new.charges == Some(0)
    {
        return;
    }
    match statuses.active.iter_mut().find(|s| s.status == new.status) {
        Some(existing) => {
            existing.remaining_secs = existing.remaining_secs.max(new.remaining_secs);
            existing.potency = existing.potency.max(new.potency);
            existing.charges = match (existing.charges, new.charges) {
                (Some(old), Some(fresh)) => Some(old.max(fresh)),
                (_, fresh) => fresh,
            };
        }
        None => statuses.active.push(new),
    }
}

/// A status is over when its time runs out or, for hit-based statuses, its charges are used up.
pub fn is_expired(status: &ActiveStatus) -> bool {
    status.remaining_secs <= 0.0 || status.charges == Some(0)
}

/// How many whole-second marks the timer crossed going from `before` to `after` seconds left.
///
/// Damage and healing over time happen in **pulses**, once per second, instead of a sliver every
/// gameplay tick: easier to read as floating numbers, and progression gets one `DamageDealt`
/// per second instead of sixty. Counting the whole seconds crossed by the *remaining* time
/// means we need no extra timer: a 6 s poison pulses at 5, 4, 3, 2, 1 and 0 s left (6 pulses).
pub fn pulses_between(before: f32, after: f32) -> u32 {
    if !before.is_finite() || !after.is_finite() {
        return 0;
    }
    (before.ceil() - after.max(0.0).ceil()).max(0.0) as u32
}

/// Looks up how a status behaves. `None` for statuses missing from the registry.
fn behaviors<'a>(
    statuses: &'a StatusEffects,
    defs: &'a Registry<StatusDef>,
) -> impl Iterator<Item = (StatusBehavior, &'a ActiveStatus)> + 'a {
    statuses
        .active
        .iter()
        .filter_map(|active| defs.get(active.status).map(|def| (def.behavior, active)))
}

/// True while any `Immobilized` status (frozen, stunned) is active: the entity can't move,
/// attack, drink or throw.
pub fn is_immobilized(statuses: &StatusEffects, defs: &Registry<StatusDef>) -> bool {
    behaviors(statuses, defs).any(|(behavior, _)| behavior == StatusBehavior::Immobilized)
}

/// Multiplier on movement speed from statuses: the product of every `MoveSpeed` potency
/// (slow < 1.0 < haste), and `0.0` while immobilized. `1.0` with no relevant status.
pub fn move_speed_multiplier(statuses: &StatusEffects, defs: &Registry<StatusDef>) -> f32 {
    if is_immobilized(statuses, defs) {
        return 0.0;
    }
    product_of(statuses, defs, |b| b == StatusBehavior::MoveSpeed)
}

/// Multiplier on damage *dealt* from statuses: the product of every `DamageDealt` potency.
/// `1.0` with no relevant status.
pub fn damage_multiplier(statuses: &StatusEffects, defs: &Registry<StatusDef>) -> f32 {
    product_of(statuses, defs, |b| b == StatusBehavior::DamageDealt)
}

/// Multiplies the potencies of matching statuses. Never negative, never NaN.
fn product_of(
    statuses: &StatusEffects,
    defs: &Registry<StatusDef>,
    matches: impl Fn(StatusBehavior) -> bool,
) -> f32 {
    let product: f32 = behaviors(statuses, defs)
        .filter(|(behavior, _)| matches(*behavior))
        .map(|(_, active)| active.potency.max(0.0))
        .product();
    if product.is_finite() { product } else { 1.0 }
}

/// What statuses add to each stat, indexed like `Stats::status` (`Stat::index`). The effects
/// module writes this into `Stats::status` every gameplay tick.
pub fn stat_bonuses(statuses: &StatusEffects, defs: &Registry<StatusDef>) -> [f32; 5] {
    let mut bonuses = [0.0; 5];
    for (behavior, active) in behaviors(statuses, defs) {
        if let StatusBehavior::StatBoost(stat) = behavior {
            bonuses[stat.index()] += active.potency;
        }
    }
    bonuses
}

/// Convenience for one stat (e.g. the UI showing "+10 Strength from potions").
pub fn stat_bonus(statuses: &StatusEffects, defs: &Registry<StatusDef>, stat: Stat) -> f32 {
    stat_bonuses(statuses, defs)[stat.index()]
}

// ---------------------------------------------------------------------------------------------
// Throwing
// ---------------------------------------------------------------------------------------------

/// How far a potion flies at Dexterity 0 (world units). `progression::throw_range_multiplier`
/// stretches it up to ×1.5.
pub const BASE_THROW_RANGE: f32 = 8.0;
/// Horizontal speed of a thrown potion (world units per second).
pub const THROW_SPEED: f32 = 10.0;
/// Even a throw at your own feet takes this long, so you see the bottle fly.
pub const MIN_FLIGHT_SECS: f32 = 0.25;

/// Where a throw aimed at `aim` from `from` actually lands.
///
/// - Too far: it falls short, at `max_range` in the aimed direction.
/// - `deviation_radians` turns the throw left (+) or right (−) around the thrower (inaccuracy).
///
/// The landing keeps the height of `aim` (the ground the player clicked).
pub fn throw_landing(from: Vec3, aim: Vec3, max_range: f32, deviation_radians: f32) -> Vec3 {
    let offset = Vec3::new(aim.x - from.x, 0.0, aim.z - from.z);
    let distance = offset.length();
    // `clamp_length_max` keeps the direction and shortens the vector if needed; it's safe for a
    // zero vector, unlike `normalize()`.
    let clamped = offset.clamp_length_max(max_range.max(0.0));
    let turned = if deviation_radians.is_finite() && distance > 0.0 {
        Quat::from_rotation_y(deviation_radians) * clamped
    } else {
        clamped
    };
    Vec3::new(from.x + turned.x, aim.y, from.z + turned.z)
}

/// How long a throw over `distance` takes to land.
pub fn flight_secs(distance: f32) -> f32 {
    (distance / THROW_SPEED).max(MIN_FLIGHT_SECS)
}

/// How high above the straight line the bottle flies at mid-flight: longer throws arc higher.
pub fn arc_peak(distance: f32) -> f32 {
    0.5 + 0.25 * distance
}

/// Position along the throw at progress `t` (0 = thrown, 1 = landed): a straight line from
/// `start` to `end` plus a parabola `4t(1 − t)` that peaks at `peak` halfway.
pub fn arc_position(start: Vec3, end: Vec3, peak: f32, t: f32) -> Vec3 {
    let t = t.clamp(0.0, 1.0);
    start.lerp(end, t) + Vec3::Y * peak * 4.0 * t * (1.0 - t)
}

/// Horizontal distance (ignoring height), used for splash radius checks: a potion shattering
/// at someone's feet should hit them however tall they are.
pub fn horizontal_distance(a: Vec3, b: Vec3) -> f32 {
    Vec3::new(a.x - b.x, 0.0, a.z - b.z).length()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::StatusId;

    const SLOW: StatusId = StatusId("slow");
    const HASTE: StatusId = StatusId("haste");
    const ICE: StatusId = StatusId("ice");
    const RAGE: StatusId = StatusId("rage");
    const MIGHT: StatusId = StatusId("might");
    const BULK: StatusId = StatusId("bulk");

    fn defs() -> Registry<StatusDef> {
        let mut defs = Registry::default();
        for (id, behavior) in [
            (SLOW, StatusBehavior::MoveSpeed),
            (HASTE, StatusBehavior::MoveSpeed),
            (ICE, StatusBehavior::Immobilized),
            (RAGE, StatusBehavior::DamageDealt),
            (MIGHT, StatusBehavior::StatBoost(Stat::Strength)),
            (BULK, StatusBehavior::StatBoost(Stat::Strength)),
        ] {
            defs.register(StatusDef {
                id,
                name: "test",
                behavior,
                beneficial: false,
            });
        }
        defs
    }

    fn status(status: StatusId, secs: f32, potency: f32) -> ActiveStatus {
        ActiveStatus {
            status,
            remaining_secs: secs,
            potency,
            charges: None,
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn same_status_refreshes_instead_of_stacking() {
        let mut statuses = StatusEffects::default();
        add_or_refresh(&mut statuses, status(SLOW, 3.0, 0.5));
        add_or_refresh(&mut statuses, status(SLOW, 5.0, 0.2));
        assert_eq!(statuses.active.len(), 1);
        assert_eq!(statuses.active[0].remaining_secs, 5.0);
        assert_eq!(statuses.active[0].potency, 0.5);

        add_or_refresh(&mut statuses, status(HASTE, 2.0, 1.5));
        assert_eq!(statuses.active.len(), 2);
    }

    #[test]
    fn charges_top_up_and_expire() {
        let mut statuses = StatusEffects::default();
        let coating = ActiveStatus {
            charges: Some(5),
            ..status(RAGE, 100.0, 1.0)
        };
        add_or_refresh(&mut statuses, coating);
        statuses.active[0].charges = Some(1);
        add_or_refresh(&mut statuses, coating);
        assert_eq!(statuses.active[0].charges, Some(5));

        statuses.active[0].charges = Some(0);
        assert!(is_expired(&statuses.active[0]));
        assert!(is_expired(&status(RAGE, 0.0, 1.0)));
        assert!(!is_expired(&status(RAGE, 0.1, 1.0)));
    }

    #[test]
    fn useless_or_broken_applications_are_ignored() {
        let mut statuses = StatusEffects::default();
        add_or_refresh(&mut statuses, status(SLOW, 0.0, 0.5));
        add_or_refresh(&mut statuses, status(SLOW, f32::NAN, 0.5));
        add_or_refresh(&mut statuses, status(SLOW, 2.0, f32::INFINITY));
        add_or_refresh(
            &mut statuses,
            ActiveStatus {
                charges: Some(0),
                ..status(SLOW, 2.0, 0.5)
            },
        );
        assert!(statuses.active.is_empty());
    }

    #[test]
    fn pulses_once_per_second() {
        // 6 s at 60 ticks per second → exactly 6 pulses.
        let mut remaining: f32 = 6.0;
        let mut pulses = 0;
        while remaining > 0.0 {
            let before = remaining;
            remaining -= 1.0 / 60.0;
            pulses += pulses_between(before, remaining);
        }
        assert_eq!(pulses, 6);
        // A huge step can't pulse more often than the time that was actually left.
        assert_eq!(pulses_between(2.5, -10.0), 3);
        assert_eq!(pulses_between(f32::NAN, 1.0), 0);
    }

    #[test]
    fn multipliers_and_immobilization() {
        let defs = defs();
        let mut statuses = StatusEffects::default();
        assert_eq!(move_speed_multiplier(&statuses, &defs), 1.0);
        assert_eq!(damage_multiplier(&statuses, &defs), 1.0);

        add_or_refresh(&mut statuses, status(SLOW, 3.0, 0.5));
        add_or_refresh(&mut statuses, status(HASTE, 3.0, 1.5));
        add_or_refresh(&mut statuses, status(RAGE, 3.0, 1.25));
        assert!(close(move_speed_multiplier(&statuses, &defs), 0.75));
        assert!(close(damage_multiplier(&statuses, &defs), 1.25));
        assert!(!is_immobilized(&statuses, &defs));

        add_or_refresh(&mut statuses, status(ICE, 3.0, 1.0));
        assert!(is_immobilized(&statuses, &defs));
        assert_eq!(move_speed_multiplier(&statuses, &defs), 0.0);
    }

    #[test]
    fn stat_boosts_add_up_across_statuses() {
        let defs = defs();
        let mut statuses = StatusEffects::default();
        add_or_refresh(&mut statuses, status(MIGHT, 3.0, 10.0));
        add_or_refresh(&mut statuses, status(BULK, 3.0, 5.0));
        // Unknown statuses are ignored rather than crashing.
        add_or_refresh(&mut statuses, status(StatusId("unknown"), 3.0, 99.0));
        assert_eq!(stat_bonus(&statuses, &defs, Stat::Strength), 15.0);
        assert_eq!(stat_bonus(&statuses, &defs, Stat::Magic), 0.0);
    }

    #[test]
    fn throws_fall_short_and_deviate() {
        let from = Vec3::new(0.0, 1.0, 0.0);
        let near = throw_landing(from, Vec3::new(3.0, 0.0, 0.0), 8.0, 0.0);
        assert!(close(near.x, 3.0) && near.y == 0.0);

        let far = throw_landing(from, Vec3::new(20.0, 0.5, 0.0), 8.0, 0.0);
        assert!(close(far.x, 8.0) && far.y == 0.5);

        // 90° to the left of +X (rotating around Y) is −Z.
        let turned = throw_landing(
            from,
            Vec3::new(4.0, 0.0, 0.0),
            8.0,
            std::f32::consts::FRAC_PI_2,
        );
        assert!(close(turned.x, 0.0) && close(turned.z, -4.0));

        // Throwing at your own feet is fine (no NaN from normalizing a zero vector).
        let feet = throw_landing(from, Vec3::ZERO, 8.0, 0.3);
        assert!(feet.is_finite());
    }

    #[test]
    fn arc_starts_and_ends_on_the_line() {
        let (start, end) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(8.0, 0.0, 0.0));
        assert_eq!(arc_position(start, end, 2.0, 0.0), start);
        assert_eq!(arc_position(start, end, 2.0, 1.0), end);
        let mid = arc_position(start, end, 2.0, 0.5);
        assert!(close(mid.y, 0.5 + 2.0));
        assert_eq!(flight_secs(0.0), MIN_FLIGHT_SECS);
        assert!(close(
            horizontal_distance(Vec3::new(3.0, 5.0, 4.0), Vec3::ZERO),
            5.0
        ));
    }
}
