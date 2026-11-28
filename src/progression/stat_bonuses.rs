//! What stats do: pure formulas other modules call (player movement, combat, health).
//!
//! Every function takes an **effective** stat (`Stats::effective`: trained + gear + status),
//! because potions and gear should count. Stats run from 0 to `MAX_STAT` (999); gear and
//! potions may push them a bit higher, which keeps working (the curves just continue), but
//! values are clamped to `0..=2 × MAX_STAT` and NaN counts as 0 so results stay finite.
//!
//! The curves are gentle: a character with the starting 10 in every stat is almost exactly
//! "base", and a stat at S grade (900+) roughly doubles what it affects.

use crate::core::races::RaceDef;
use crate::core::stats::{MAX_STAT, Stat};

/// Cleans a stat value: NaN → 0, clamped to `0..=2 × MAX_STAT`.
fn sane(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 2.0 * MAX_STAT as f32)
    }
}

/// A stat as a fraction of `MAX_STAT` (0 at 0, 1 at 999).
fn fraction(value: f32) -> f32 {
    sane(value) / MAX_STAT as f32
}

// ---------------------------------------------------------------------------------------------
// Race talent
// ---------------------------------------------------------------------------------------------

/// How much faster `race` trains `stat`: the race's talent (`RaceDef::talent`), 1.0 for the
/// stats it has no talent for. Multiplies every `StatXpGained` before it's added. Kept within
/// `1.0..=2.0` so broken content can't stall or explode growth.
pub fn talent_multiplier(race: &RaceDef, stat: Stat) -> f32 {
    race.talent
        .iter()
        .find(|(s, _)| *s == stat)
        .map_or(1.0, |(_, m)| {
            if m.is_finite() {
                m.clamp(1.0, 2.0)
            } else {
                1.0
            }
        })
}

// ---------------------------------------------------------------------------------------------
// Toughness
// ---------------------------------------------------------------------------------------------

/// Max health per point of Toughness.
pub const HEALTH_PER_TOUGHNESS: f32 = 0.4;

/// Max health: `base + 0.4 × Toughness`.
/// `base` is the character's `CharacterDef::max_health`. 100 base: 104 at the starting 10,
/// 300 at 500, ~500 at 999.
pub fn max_health(base_max_health: f32, toughness: f32) -> f32 {
    base_max_health + HEALTH_PER_TOUGHNESS * sane(toughness)
}

/// Highest damage reduction from Toughness alone.
pub const MAX_TOUGHNESS_REDUCTION: f32 = 0.5;
/// Toughness at which you get half of `MAX_TOUGHNESS_REDUCTION`.
pub const TOUGHNESS_HALF_REDUCTION: f32 = 500.0;

/// Fraction of incoming damage that Toughness removes (0..0.5), applied after `Armor`:
/// `damage × (1 − damage_reduction(toughness))`.
///
/// `0.5 × T / (T + 500)`: diminishing returns, never reaches 50%.
/// 10 → 1%, 500 → 25%, 999 → 33%.
pub fn damage_reduction(toughness: f32) -> f32 {
    let t = sane(toughness);
    MAX_TOUGHNESS_REDUCTION * t / (t + TOUGHNESS_HALF_REDUCTION)
}

// ---------------------------------------------------------------------------------------------
// Agility
// ---------------------------------------------------------------------------------------------

/// Extra movement speed at Agility 999 (+50%).
pub const AGILITY_MAX_MOVE_BONUS: f32 = 0.5;
/// Extra attack speed at Agility 999 (+60%).
pub const AGILITY_MAX_ATTACK_SPEED_BONUS: f32 = 0.6;

/// Movement speed multiplier: `1 + 0.5 × Agility / 999`. 10 → ×1.005, 999 → ×1.5.
/// Multiply `MoveSpeed` by this (and by `ENCUMBERED_SPEED_MULTIPLIER` when encumbered).
pub fn move_speed_multiplier(agility: f32) -> f32 {
    1.0 + AGILITY_MAX_MOVE_BONUS * fraction(agility)
}

/// Attack cooldown multiplier: `1 / (1 + 0.6 × Agility / 999)`. 999 → ×0.625 (attacks 60%
/// more often). Multiply `WeaponStats::cooldown` by this.
pub fn attack_cooldown_multiplier(agility: f32) -> f32 {
    1.0 / (1.0 + AGILITY_MAX_ATTACK_SPEED_BONUS * fraction(agility))
}

// ---------------------------------------------------------------------------------------------
// Strength
// ---------------------------------------------------------------------------------------------

/// Extra melee damage at Strength 999 (+100%).
pub const STRENGTH_MAX_DAMAGE_BONUS: f32 = 1.0;

/// Melee damage multiplier: `1 + Strength / 999`. 10 → ×1.01, 500 → ×1.5, 999 → ×2.
/// (Carrying capacity from Strength is `stats::carry_capacity` in core.)
pub fn melee_damage_multiplier(strength: f32) -> f32 {
    1.0 + STRENGTH_MAX_DAMAGE_BONUS * fraction(strength)
}

// ---------------------------------------------------------------------------------------------
// Magic
// ---------------------------------------------------------------------------------------------

/// Extra spell power at Magic 999 (+100%).
pub const MAGIC_MAX_POWER_BONUS: f32 = 1.0;
/// Extra casting speed at Magic 999 (+60%, i.e. cooldowns ×0.625).
pub const MAGIC_MAX_COOLDOWN_BONUS: f32 = 0.6;

/// Spell power multiplier (ability damage, healing, status potency): `1 + Magic / 999`.
/// Staff basic attacks use it too.
pub fn spell_power_multiplier(magic: f32) -> f32 {
    1.0 + MAGIC_MAX_POWER_BONUS * fraction(magic)
}

/// Ability cooldown multiplier: `1 / (1 + 0.6 × Magic / 999)`. 999 → ×0.625.
/// Multiply `AbilityDef::cooldown` by this.
pub fn spell_cooldown_multiplier(magic: f32) -> f32 {
    1.0 / (1.0 + MAGIC_MAX_COOLDOWN_BONUS * fraction(magic))
}

// ---------------------------------------------------------------------------------------------
// Dexterity
// ---------------------------------------------------------------------------------------------

/// Critical hit chance with Dexterity 0.
pub const BASE_CRIT_CHANCE: f32 = 0.05;
/// Extra critical hit chance at Dexterity 999.
pub const DEXTERITY_MAX_CRIT_BONUS: f32 = 0.25;
/// Damage multiplier of a critical hit.
pub const CRIT_DAMAGE_MULTIPLIER: f32 = 1.5;
/// Random aim spread (degrees, either side) for projectiles and throws at Dexterity 0.
pub const BASE_AIM_SPREAD_DEGREES: f32 = 10.0;
/// Aim spread at Dexterity 999.
pub const MIN_AIM_SPREAD_DEGREES: f32 = 1.0;
/// Extra throw/projectile range at Dexterity 999 (+50%).
pub const DEXTERITY_MAX_RANGE_BONUS: f32 = 0.5;

/// Chance (0..1) that a hit is critical: `0.05 + 0.25 × Dexterity / 999`, at most 0.5.
/// 10 → ~5%, 999 → 30%. A critical hit deals `CRIT_DAMAGE_MULTIPLIER` (×1.5) damage.
pub fn crit_chance(dexterity: f32) -> f32 {
    (BASE_CRIT_CHANCE + DEXTERITY_MAX_CRIT_BONUS * fraction(dexterity)).min(0.5)
}

/// Accuracy: the largest random angle (degrees, left or right) a projectile or throw can
/// deviate from where you aimed. 10° at Dexterity 0, down to 1° at 999 (never below 0).
pub fn aim_spread_degrees(dexterity: f32) -> f32 {
    let span = BASE_AIM_SPREAD_DEGREES - MIN_AIM_SPREAD_DEGREES;
    (BASE_AIM_SPREAD_DEGREES - span * fraction(dexterity)).max(0.0)
}

/// Range multiplier for throws and projectiles: `1 + 0.5 × Dexterity / 999`.
pub fn throw_range_multiplier(dexterity: f32) -> f32 {
    1.0 + DEXTERITY_MAX_RANGE_BONUS * fraction(dexterity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talent_multiplies_only_the_talented_stats() {
        use crate::core::ids::{BodyId, RaceId};
        use crate::core::rigs::RigTemplate;
        let mut avian = RaceDef {
            id: RaceId("avian"),
            name: "Avian",
            rig: RigTemplate::Skinned,
            body: BodyId("medium"),
            starting_stats: [10; 5],
            talent: &[(Stat::Agility, 1.15), (Stat::Dexterity, 1.15)],
        };
        assert_eq!(talent_multiplier(&avian, Stat::Agility), 1.15);
        assert_eq!(talent_multiplier(&avian, Stat::Dexterity), 1.15);
        assert_eq!(talent_multiplier(&avian, Stat::Strength), 1.0);
        // Broken numbers are kept in range.
        avian.talent = &[(Stat::Agility, f32::NAN), (Stat::Magic, 50.0)];
        assert_eq!(talent_multiplier(&avian, Stat::Agility), 1.0);
        assert_eq!(talent_multiplier(&avian, Stat::Magic), 2.0);
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    const MAX: f32 = MAX_STAT as f32;

    #[test]
    fn toughness() {
        assert!(close(max_health(100.0, 10.0), 104.0));
        assert!(close(max_health(100.0, 500.0), 300.0));
        assert_eq!(damage_reduction(0.0), 0.0);
        assert!(close(damage_reduction(500.0), 0.25));
        assert!(damage_reduction(MAX) < MAX_TOUGHNESS_REDUCTION);
        assert!(damage_reduction(MAX) > damage_reduction(500.0));
    }

    #[test]
    fn agility() {
        assert_eq!(move_speed_multiplier(0.0), 1.0);
        assert!(close(move_speed_multiplier(MAX), 1.5));
        assert_eq!(attack_cooldown_multiplier(0.0), 1.0);
        assert!(close(attack_cooldown_multiplier(MAX), 0.625));
    }

    #[test]
    fn strength_and_magic() {
        assert!(close(melee_damage_multiplier(MAX), 2.0));
        assert!(close(melee_damage_multiplier(500.0), 1.5005));
        assert!(close(spell_power_multiplier(MAX), 2.0));
        assert!(close(spell_cooldown_multiplier(MAX), 0.625));
    }

    #[test]
    fn dexterity() {
        assert!(close(crit_chance(0.0), 0.05));
        assert!(close(crit_chance(MAX), 0.3));
        assert!(close(aim_spread_degrees(0.0), 10.0));
        assert!(close(aim_spread_degrees(MAX), 1.0));
        assert!(close(throw_range_multiplier(MAX), 1.5));
    }

    #[test]
    fn weird_inputs_stay_finite() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -50.0, 1.0e9] {
            for value in [
                max_health(100.0, bad),
                damage_reduction(bad),
                move_speed_multiplier(bad),
                attack_cooldown_multiplier(bad),
                melee_damage_multiplier(bad),
                spell_power_multiplier(bad),
                spell_cooldown_multiplier(bad),
                crit_chance(bad),
                aim_spread_degrees(bad),
                throw_range_multiplier(bad),
            ] {
                assert!(value.is_finite() && value >= 0.0, "{bad} -> {value}");
            }
        }
        assert!(crit_chance(1.0e9) <= 0.5);
    }
}
