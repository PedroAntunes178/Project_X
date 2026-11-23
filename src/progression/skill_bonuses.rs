//! What skill levels do: pure formulas other modules call (foraging, crafting, runes, combat,
//! inventory). All of them take plain numbers and return plain numbers, so they are easy to
//! test and to tune in one place.
//!
//! ## Tiers and "on-level"
//! Recipes and abilities have a tier (1, 2, 3...). A tier is *on-level* for a skill at
//! `tier_level(tier)`: level 1 for tier 1, level 6 for tier 2, level 11 for tier 3 (a new tier
//! every `TIER_LEVEL_STEP` levels, like loot tiers every 5 floors). Most formulas look at the
//! **margin** = skill level − `tier_level(tier)`: positive when you're better than needed,
//! negative when you're reaching above your skill.
//!
//! Chances are in `0.0..=1.0`; roll them with a `RunRng` fork in the calling module.

/// Skill levels between two tiers (see the module docs).
pub const TIER_LEVEL_STEP: u32 = 5;

/// The skill level at which recipes/abilities of `tier` are on-level. Tier 0 counts as tier 1.
pub fn tier_level(tier: u32) -> u32 {
    1 + (tier.max(1) - 1) * TIER_LEVEL_STEP
}

/// `level − tier_level(tier)` as a float (negative = reaching above your skill).
pub fn tier_margin(level: u32, tier: u32) -> f32 {
    level as f32 - tier_level(tier) as f32
}

/// "Per level above 1" helper: level 1 → 0, level 5 → 4. Level 0 is treated as 1.
fn levels_trained(level: u32) -> f32 {
    level.saturating_sub(1) as f32
}

// ---------------------------------------------------------------------------------------------
// Foraging
// ---------------------------------------------------------------------------------------------

/// Extra yield per Foraging level above 1 (+5%).
pub const FORAGING_YIELD_PER_LEVEL: f32 = 0.05;
/// Highest foraging bonus (+100%: double yield at level 21).
pub const FORAGING_MAX_BONUS: f32 = 1.0;

/// Extra fraction of items when gathering: `0.05 × (level − 1)`, at most `1.0`.
/// Level 1 → +0%, level 11 → +50%, level 21+ → +100%.
pub fn foraging_yield_bonus(level: u32) -> f32 {
    (FORAGING_YIELD_PER_LEVEL * levels_trained(level)).min(FORAGING_MAX_BONUS)
}

/// How many items one gathering gives: `base × (1 + foraging_yield_bonus)`, where the
/// fractional part becomes one more item if `roll < fraction`.
///
/// `roll` is a random number in `0.0..1.0` from the caller's `RunRng`, which keeps this
/// function pure. Example: base 2 at level 6 = 2.5 items, so 2 or 3 with equal odds.
pub fn foraging_yield(base_amount: u32, level: u32, roll: f32) -> u32 {
    let expected = base_amount as f32 * (1.0 + foraging_yield_bonus(level));
    let whole = expected.floor();
    let extra = if roll < expected - whole { 1 } else { 0 };
    whole as u32 + extra
}

// ---------------------------------------------------------------------------------------------
// Potion making and cooking
// ---------------------------------------------------------------------------------------------

/// Brew failure chance when the recipe is exactly on-level.
pub const BREW_BASE_FAILURE: f32 = 0.15;
/// Failure chance removed per level above the recipe's tier level.
pub const BREW_FAILURE_PER_LEVEL_ABOVE: f32 = 0.03;
/// Failure chance added per level below the recipe's tier level.
pub const BREW_FAILURE_PER_LEVEL_BELOW: f32 = 0.12;
/// Even the worst brewer succeeds sometimes.
pub const BREW_MAX_FAILURE: f32 = 0.9;

/// Chance (0..1) that brewing a recipe of `recipe_tier` fails and gives a Spoiled Brew.
///
/// On-level: 15%. Each Potion Making level above the recipe's tier level removes 3%
/// (0% at 5 levels above). Each level below adds 12%, up to 90%.
/// Examples: tier 1 at level 1 = 15%, at level 6 = 0%; tier 2 at level 1 = 75%.
pub fn brew_failure_chance(potion_making_level: u32, recipe_tier: u32) -> f32 {
    let margin = tier_margin(potion_making_level, recipe_tier);
    let chance = if margin >= 0.0 {
        BREW_BASE_FAILURE - BREW_FAILURE_PER_LEVEL_ABOVE * margin
    } else {
        BREW_BASE_FAILURE + BREW_FAILURE_PER_LEVEL_BELOW * -margin
    };
    // Floating-point subtraction can leave a crumb like 0.000000015 where the answer is 0.
    if chance < 1e-6 {
        return 0.0;
    }
    chance.clamp(0.0, BREW_MAX_FAILURE)
}

/// Quality per level of margin, for potions and food.
pub const CRAFT_QUALITY_PER_LEVEL: f32 = 0.04;
/// Lowest crafted quality (barely managing an above-level recipe).
pub const CRAFT_MIN_QUALITY: f32 = 0.75;
/// Highest crafted quality (a master brewing a simple recipe).
pub const CRAFT_MAX_QUALITY: f32 = 1.5;

/// Potency multiplier for a brewed potion (multiply its effects' potency and/or duration).
///
/// `1 + 0.04 × margin`, clamped to `0.75..=1.5`. On-level = 1.0; ten levels above = 1.4.
pub fn potion_quality(potion_making_level: u32, recipe_tier: u32) -> f32 {
    craft_quality(potion_making_level, recipe_tier)
}

/// Effect multiplier for cooked food. Same curve as `potion_quality`, with Cooking.
pub fn cooking_quality(cooking_level: u32, recipe_tier: u32) -> f32 {
    craft_quality(cooking_level, recipe_tier)
}

fn craft_quality(level: u32, tier: u32) -> f32 {
    (1.0 + CRAFT_QUALITY_PER_LEVEL * tier_margin(level, tier))
        .clamp(CRAFT_MIN_QUALITY, CRAFT_MAX_QUALITY)
}

// ---------------------------------------------------------------------------------------------
// Runes
// ---------------------------------------------------------------------------------------------

/// Mishap chance added per Rune Reading level below the rune's tier level.
pub const MISHAP_PER_LEVEL_BELOW: f32 = 0.1;
/// Highest reading mishap chance.
pub const MAX_MISHAP: f32 = 0.9;

/// Chance (0..1) of a mishap when reading a rune of `tier`.
///
/// Reading at or below your level is safe (0%). Each Rune Reading level short of the tier
/// level adds 10%, up to 90%. Tier 1 is always safe; tier 2 at level 1 = 50%.
pub fn rune_reading_mishap_chance(rune_reading_level: u32, tier: u32) -> f32 {
    let short = -tier_margin(rune_reading_level, tier);
    (MISHAP_PER_LEVEL_BELOW * short).clamp(0.0, MAX_MISHAP)
}

/// Lowest success chance when inscribing a *known* ability far above your level.
pub const MIN_INSCRIBING_SUCCESS: f32 = 0.3;
/// Success chance lost per Rune Inscribing level below the ability's tier level.
pub const INSCRIBING_FAILURE_PER_LEVEL_BELOW: f32 = 0.08;

/// Chance (0..1) that inscribing a *known* ability of `tier` works (on failure the ink is
/// spent and the slot stays as it was; the runes module decides the details).
///
/// 100% at or above the tier level; −8% per level short, at least 30%.
/// For *unread* runes use `blind_inscribe_chances` instead.
pub fn inscribing_success(rune_inscribing_level: u32, tier: u32) -> f32 {
    let short = (-tier_margin(rune_inscribing_level, tier)).max(0.0);
    (1.0 - INSCRIBING_FAILURE_PER_LEVEL_BELOW * short).clamp(MIN_INSCRIBING_SUCCESS, 1.0)
}

/// Rune Ink per inscription for each ability tier, before the skill discount.
pub const INK_PER_TIER: u32 = 2;
/// Rune Inscribing levels needed to save one ink.
pub const INK_DISCOUNT_EVERY_LEVELS: u32 = 5;

/// Rune Ink needed to inscribe an ability of `ability_tier` (minimum 1).
///
/// `2 × tier − (level − 1) / 5` (integer division), at least 1.
/// Tier 1: 2 ink, 1 from level 6. Tier 3: 6 ink, 4 at level 11.
/// Field rune stones add `difficulty::FIELD_EXTRA_INK` on top (the runes module does that).
pub fn rune_ink_cost(ability_tier: u32, rune_inscribing_level: u32) -> u32 {
    let base = INK_PER_TIER * ability_tier.max(1);
    let discount = rune_inscribing_level.saturating_sub(1) / INK_DISCOUNT_EVERY_LEVELS;
    base.saturating_sub(discount).max(1)
}

/// What can happen when blind inscribing an unread rune. See `blind_inscribe_chances`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlindInscribeOutcome {
    /// The ability is inscribed and now known.
    Success,
    /// The rune breaks; nothing is inscribed.
    Shatter,
    /// Hurts the inscriber (damage or a negative status).
    Backfire,
    /// A curse fills the slot until the rune teacher removes it.
    Curse,
}

/// The chance of each blind-inscribing outcome. The four chances always add up to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlindInscribeChances {
    pub success: f32,
    pub shatter: f32,
    pub backfire: f32,
    pub curse: f32,
}

/// Success chance for a blind inscription exactly on-level.
pub const BLIND_BASE_SUCCESS: f32 = 0.5;
/// Success chance gained (or lost) per level of margin.
pub const BLIND_SUCCESS_PER_LEVEL: f32 = 0.06;
/// Blind inscribing is never certain...
pub const BLIND_MAX_SUCCESS: f32 = 0.9;
/// ...and never hopeless.
pub const BLIND_MIN_SUCCESS: f32 = 0.05;
/// How a failure splits between shatter, backfire and curse (adds up to 1).
pub const BLIND_FAILURE_SPLIT: (f32, f32, f32) = (0.5, 0.3, 0.2);

/// Outcome chances for blind inscribing an unread rune of `tier`.
///
/// The skill used is the **average of Rune Reading and Rune Inscribing**: you need to sense
/// what the rune is *and* write it well. Success = `0.5 + 0.06 × margin`, clamped to
/// `0.05..=0.9`. The rest is failure, split 50% shatter, 30% backfire, 20% curse.
/// Examples: tier 1 with both skills at 1 = 50% success; with both at 6 = 80%.
pub fn blind_inscribe_chances(
    tier: u32,
    rune_reading_level: u32,
    rune_inscribing_level: u32,
) -> BlindInscribeChances {
    let skill = (rune_reading_level as f32 + rune_inscribing_level as f32) / 2.0;
    let margin = skill - tier_level(tier) as f32;
    let success = (BLIND_BASE_SUCCESS + BLIND_SUCCESS_PER_LEVEL * margin)
        .clamp(BLIND_MIN_SUCCESS, BLIND_MAX_SUCCESS);
    BlindInscribeChances::from_success(success)
}

impl BlindInscribeChances {
    fn from_success(success: f32) -> Self {
        let success = success.clamp(0.0, 1.0);
        let failure = 1.0 - success;
        let (shatter, backfire, curse) = BLIND_FAILURE_SPLIT;
        Self {
            success,
            shatter: failure * shatter,
            backfire: failure * backfire,
            curse: failure * curse,
        }
    }

    /// The same chances with `risk` (0..1) moved from success to the failures, e.g.
    /// `difficulty::FIELD_BLIND_INSCRIBE_RISK` at a field rune stone.
    pub fn with_extra_risk(self, risk: f32) -> Self {
        Self::from_success(self.success - risk.max(0.0))
    }

    /// Picks an outcome from a random `roll` in `0.0..1.0` (from the caller's `RunRng`).
    pub fn outcome(&self, roll: f32) -> BlindInscribeOutcome {
        if roll < self.success {
            BlindInscribeOutcome::Success
        } else if roll < self.success + self.shatter {
            BlindInscribeOutcome::Shatter
        } else if roll < self.success + self.shatter + self.backfire {
            BlindInscribeOutcome::Backfire
        } else {
            BlindInscribeOutcome::Curse
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Proficiencies
// ---------------------------------------------------------------------------------------------

/// Extra weapon damage per proficiency level above 1 (+3%).
pub const WEAPON_DAMAGE_PER_LEVEL: f32 = 0.03;
/// Highest weapon proficiency multiplier.
pub const WEAPON_MAX_MULTIPLIER: f32 = 2.5;

/// Damage multiplier from the equipped weapon family's proficiency (Sword, Staff).
///
/// `1 + 0.03 × (level − 1)`, at most 2.5. Level 1 = ×1.0, level 11 = ×1.3.
/// Combines (multiplies) with the stat multipliers in `stat_bonuses`.
pub fn weapon_damage_multiplier(proficiency_level: u32) -> f32 {
    (1.0 + WEAPON_DAMAGE_PER_LEVEL * levels_trained(proficiency_level)).min(WEAPON_MAX_MULTIPLIER)
}

/// Extra armor per proficiency level above 1 (+4%).
pub const ARMOR_BONUS_PER_LEVEL: f32 = 0.04;
/// Highest armor proficiency multiplier.
pub const ARMOR_MAX_MULTIPLIER: f32 = 2.0;

/// Multiplier for the flat damage reduction of worn armor (`ArmorInfo::armor`), from the
/// proficiency of that armor's class (Light Armor, Heavy Armor).
///
/// `1 + 0.04 × (level − 1)`, at most 2.0. Level 1 = ×1.0, level 11 = ×1.4.
pub fn armor_bonus(proficiency_level: u32) -> f32 {
    (1.0 + ARMOR_BONUS_PER_LEVEL * levels_trained(proficiency_level)).min(ARMOR_MAX_MULTIPLIER)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn tier_levels() {
        assert_eq!(tier_level(0), 1);
        assert_eq!(tier_level(1), 1);
        assert_eq!(tier_level(2), 6);
        assert_eq!(tier_level(3), 11);
    }

    #[test]
    fn foraging_grows_and_caps() {
        assert_eq!(foraging_yield_bonus(1), 0.0);
        assert!(close(foraging_yield_bonus(11), 0.5));
        assert_eq!(foraging_yield_bonus(500), FORAGING_MAX_BONUS);
        // Level 6, base 2: 2.5 items -> 2 or 3.
        assert_eq!(foraging_yield(2, 6, 0.9), 2);
        assert_eq!(foraging_yield(2, 6, 0.1), 3);
        assert_eq!(foraging_yield(1, 1, 0.0), 1);
        assert_eq!(foraging_yield(3, 21, 0.99), 6);
    }

    #[test]
    fn brewing_failure_depends_on_margin() {
        assert!(close(brew_failure_chance(1, 1), 0.15));
        // 0.15 − 5 × 0.03 is 0 up to float rounding.
        assert!(close(brew_failure_chance(6, 1), 0.0));
        assert_eq!(brew_failure_chance(50, 1), 0.0);
        assert!(close(brew_failure_chance(1, 2), 0.75));
        assert_eq!(brew_failure_chance(1, 5), BREW_MAX_FAILURE);
        // Monotonic: more skill never hurts.
        for level in 1..30 {
            assert!(brew_failure_chance(level + 1, 2) <= brew_failure_chance(level, 2));
        }
    }

    #[test]
    fn crafting_quality() {
        assert_eq!(potion_quality(1, 1), 1.0);
        assert!(close(potion_quality(11, 1), 1.4));
        assert_eq!(potion_quality(99, 1), CRAFT_MAX_QUALITY);
        assert_eq!(potion_quality(1, 4), CRAFT_MIN_QUALITY);
        assert_eq!(cooking_quality(6, 2), 1.0);
    }

    #[test]
    fn reading_mishaps() {
        assert_eq!(rune_reading_mishap_chance(1, 1), 0.0);
        assert_eq!(rune_reading_mishap_chance(20, 2), 0.0);
        assert!(close(rune_reading_mishap_chance(1, 2), 0.5));
        assert_eq!(rune_reading_mishap_chance(1, 10), MAX_MISHAP);
    }

    #[test]
    fn inscribing_known_abilities() {
        assert_eq!(inscribing_success(1, 1), 1.0);
        assert!(close(inscribing_success(1, 2), 0.6));
        assert_eq!(inscribing_success(1, 9), MIN_INSCRIBING_SUCCESS);
    }

    #[test]
    fn ink_cost_has_a_minimum_of_one() {
        assert_eq!(rune_ink_cost(1, 1), 2);
        assert_eq!(rune_ink_cost(1, 6), 1);
        assert_eq!(rune_ink_cost(1, 99), 1);
        assert_eq!(rune_ink_cost(3, 1), 6);
        assert_eq!(rune_ink_cost(3, 11), 4);
        assert_eq!(rune_ink_cost(0, 1), 2);
    }

    #[test]
    fn blind_inscribing_chances_add_up() {
        for tier in 1..5 {
            for reading in [1, 5, 20] {
                for inscribing in [1, 8, 40] {
                    let c = blind_inscribe_chances(tier, reading, inscribing);
                    let total = c.success + c.shatter + c.backfire + c.curse;
                    assert!(close(total, 1.0), "{c:?}");
                    assert!((BLIND_MIN_SUCCESS..=BLIND_MAX_SUCCESS).contains(&c.success));
                }
            }
        }
        assert!(close(blind_inscribe_chances(1, 1, 1).success, 0.5));
        assert!(close(blind_inscribe_chances(1, 6, 6).success, 0.8));
        assert!(blind_inscribe_chances(3, 1, 1).success < 0.1);
    }

    #[test]
    fn blind_inscribing_outcomes_and_field_risk() {
        let c = blind_inscribe_chances(1, 1, 1); // 50% success, 25/15/10 failures
        assert_eq!(c.outcome(0.0), BlindInscribeOutcome::Success);
        assert_eq!(c.outcome(0.6), BlindInscribeOutcome::Shatter);
        assert_eq!(c.outcome(0.8), BlindInscribeOutcome::Backfire);
        assert_eq!(c.outcome(0.95), BlindInscribeOutcome::Curse);

        let field = c.with_extra_risk(0.1);
        assert!(close(field.success, 0.4));
        assert!(close(
            field.success + field.shatter + field.backfire + field.curse,
            1.0
        ));
    }

    #[test]
    fn proficiency_multipliers() {
        assert_eq!(weapon_damage_multiplier(1), 1.0);
        assert!(close(weapon_damage_multiplier(11), 1.3));
        assert_eq!(weapon_damage_multiplier(99), WEAPON_MAX_MULTIPLIER);
        assert_eq!(armor_bonus(1), 1.0);
        assert!(close(armor_bonus(11), 1.4));
        assert_eq!(armor_bonus(99), ARMOR_MAX_MULTIPLIER);
    }
}
