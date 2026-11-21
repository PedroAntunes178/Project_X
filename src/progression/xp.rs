//! Pure XP maths: applying skill and stat XP, the character level, and diminishing returns.
//!
//! Everything here is a plain function or a plain data type (no systems), so it is easy to
//! unit test and other modules can reuse it.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::skills::{SkillProgress, Skills, xp_to_next_level};
use crate::core::stats::{MAX_STAT, StatProgress, stat_xp_to_next_point};

/// Highest level a skill can reach. XP gained at this level is discarded.
///
/// The XP curve (`skills::xp_to_next_level`) already makes high levels slow; this cap mostly
/// guarantees that a huge (buggy) XP amount can't make `apply_xp` loop for ages.
pub const MAX_SKILL_LEVEL: u32 = 99;

/// How many of a character's best skills count towards their character level.
pub const CHARACTER_LEVEL_TOP_SKILLS: usize = 3;

/// Adds `amount` XP to one skill and returns how many levels it gained (0, 1 or several).
///
/// Leftover XP is kept towards the next level, so a big reward can jump several levels at once
/// and nothing is lost: with 40/50 XP at level 1, gaining 30 gives level 2 with 20 XP.
/// Amounts that are negative, zero, NaN or infinite are ignored (returns 0).
pub fn apply_xp(progress: &mut SkillProgress, amount: f32) -> u32 {
    if !amount.is_finite() || amount <= 0.0 || progress.level >= MAX_SKILL_LEVEL {
        return 0;
    }
    progress.xp += amount;

    let start = progress.level;
    // `while` instead of `if`: one big reward can cover several levels.
    while progress.level < MAX_SKILL_LEVEL {
        let needed = xp_to_next_level(progress.level);
        if progress.xp < needed {
            break;
        }
        progress.xp -= needed;
        progress.level += 1;
    }
    if progress.level >= MAX_SKILL_LEVEL {
        progress.xp = 0.0;
    }
    progress.level - start
}

/// Adds `amount` XP to one trained stat and returns how many points it gained.
///
/// Works like `apply_xp`, with `stats::stat_xp_to_next_point` as the curve and a hard cap at
/// `stats::MAX_STAT` (999). Invalid amounts are ignored.
pub fn apply_stat_xp(progress: &mut StatProgress, amount: f32) -> u32 {
    if !amount.is_finite() || amount <= 0.0 || progress.value >= MAX_STAT {
        return 0;
    }
    progress.xp += amount;

    let start = progress.value;
    while progress.value < MAX_STAT {
        let needed = stat_xp_to_next_point(progress.value);
        if progress.xp < needed {
            break;
        }
        progress.xp -= needed;
        progress.value += 1;
    }
    if progress.value >= MAX_STAT {
        progress.value = MAX_STAT;
        progress.xp = 0.0;
    }
    progress.value - start
}

/// The character level (the `Level` component of players), derived from their skills.
///
/// **Formula:** the average of the character's `CHARACTER_LEVEL_TOP_SKILLS` (3) highest skill
/// levels, rounded down, at least 1. Skills never trained count as level 1.
///
/// Why the *best* skills and not the sum: specialising (a sword fighter who never brews) should
/// not be punished, and training every skill a little should not inflate your level. The
/// level is used by `difficulty::xp_scale`, so it answers "how strong is this character in
/// what they actually do?", and monsters far below that level give little XP.
pub fn character_level(skills: &Skills) -> u32 {
    let mut levels: Vec<u32> = skills.progress.values().map(|p| p.level).collect();
    // Highest first. `Reverse` flips the ordering so `sort_unstable_by_key` sorts descending.
    levels.sort_unstable_by_key(|&level| std::cmp::Reverse(level));
    // Pad with level-1 skills so a fresh character (empty map) is level 1.
    let top = (0..CHARACTER_LEVEL_TOP_SKILLS).map(|i| levels.get(i).copied().unwrap_or(1));
    let sum: u32 = top.sum();
    (sum / CHARACTER_LEVEL_TOP_SKILLS as u32).max(1)
}

// ---------------------------------------------------------------------------------------------
// Diminishing returns per source
// ---------------------------------------------------------------------------------------------

/// How much each XP gain from the same source tires it out (see `repeat_multiplier`).
pub const FATIGUE_PER_GAIN: f32 = 0.05;
/// The least a tired source still gives, as a fraction of its normal XP.
pub const MIN_REPEAT_MULTIPLIER: f32 = 0.2;
/// Seconds (of game time) for a source's fatigue to halve again.
pub const FATIGUE_HALF_LIFE_SECS: f32 = 60.0;
/// Fatigue below this is forgotten (keeps the map small).
const FORGET_FATIGUE_BELOW: f32 = 0.05;

/// XP multiplier for a source that has already given XP `fatigue` times (recently).
///
/// `1 / (1 + 0.05 × fatigue)`, at least `MIN_REPEAT_MULTIPLIER`:
/// first gain ×1.0, after 10 gains ×0.67, after 30 ×0.4, after 80+ ×0.2.
pub fn repeat_multiplier(fatigue: f32) -> f32 {
    let fatigue = if fatigue.is_finite() {
        fatigue.max(0.0)
    } else {
        0.0
    };
    (1.0 / (1.0 + FATIGUE_PER_GAIN * fatigue)).max(MIN_REPEAT_MULTIPLIER)
}

/// What a character remembers about one XP source (an enemy they hit or that hit them).
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct SourceMemory {
    /// Roughly "how many times did this source give XP recently" (decays over time).
    pub fatigue: f32,
    /// The source's `Level` when last seen. Used for kill XP when the dead entity is already gone.
    pub level: u32,
}

/// Diminishing returns per XP source, one per player (added automatically by progression).
///
/// Repeatedly earning XP from the same enemy (letting a weak monster hit you for Toughness,
/// hitting a training dummy forever) gives less and less XP. Fatigue fades with time, so the
/// same enemy is worth full XP again after a while.
#[derive(Component, Debug, Clone, Default, Reflect)]
pub struct XpFatigue {
    pub sources: HashMap<Entity, SourceMemory>,
}

impl XpFatigue {
    /// Records one XP gain from `source` and returns the multiplier to apply to *this* gain.
    /// The first gain from a source is always ×1.0.
    pub fn gain(&mut self, source: Entity, source_level: u32) -> f32 {
        let memory = self.sources.entry(source).or_insert(SourceMemory {
            fatigue: 0.0,
            level: source_level,
        });
        let multiplier = repeat_multiplier(memory.fatigue);
        memory.fatigue += 1.0;
        memory.level = source_level;
        multiplier
    }

    /// The level `source` had when this character last got XP from it, if remembered.
    pub fn remembered_level(&self, source: Entity) -> Option<u32> {
        self.sources.get(&source).map(|m| m.level)
    }

    /// Lets fatigue fade: it halves every `FATIGUE_HALF_LIFE_SECS`. Call with the elapsed
    /// game time (`dt`); forgotten sources are removed.
    pub fn decay(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let factor = 0.5_f32.powf(dt / FATIGUE_HALF_LIFE_SECS);
        self.sources.retain(|_, memory| {
            memory.fatigue *= factor;
            memory.fatigue >= FORGET_FATIGUE_BELOW
        });
    }

    /// Forget a source completely (e.g. it died: its `Entity` id may be reused later).
    pub fn forget(&mut self, source: Entity) {
        self.sources.remove(&source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::SkillId;

    #[test]
    fn single_level_up_keeps_leftover() {
        let mut p = SkillProgress { level: 1, xp: 40.0 };
        assert_eq!(apply_xp(&mut p, 30.0), 1);
        assert_eq!(p.level, 2);
        assert!((p.xp - 20.0).abs() < 1e-4);
    }

    #[test]
    fn no_level_up_below_threshold() {
        let mut p = SkillProgress::default();
        assert_eq!(apply_xp(&mut p, 49.9), 0);
        assert_eq!(p.level, 1);
        assert!((p.xp - 49.9).abs() < 1e-4);
    }

    #[test]
    fn several_level_ups_at_once() {
        // Exactly enough XP for levels 1->2->3->4, plus 7 extra.
        let needed: f32 = (1..4).map(xp_to_next_level).sum();
        let mut p = SkillProgress::default();
        assert_eq!(apply_xp(&mut p, needed + 7.0), 3);
        assert_eq!(p.level, 4);
        assert!((p.xp - 7.0).abs() < 1e-2);
    }

    #[test]
    fn invalid_xp_is_ignored() {
        let mut p = SkillProgress::default();
        for bad in [0.0, -10.0, f32::NAN, f32::INFINITY] {
            assert_eq!(apply_xp(&mut p, bad), 0);
        }
        assert_eq!(p, SkillProgress::default());
    }

    #[test]
    fn skill_level_is_capped() {
        let mut p = SkillProgress::default();
        let gained = apply_xp(&mut p, 1.0e12);
        assert_eq!(p.level, MAX_SKILL_LEVEL);
        assert_eq!(gained, MAX_SKILL_LEVEL - 1);
        assert_eq!(p.xp, 0.0);
        assert_eq!(apply_xp(&mut p, 100.0), 0);
    }

    #[test]
    fn stat_points_follow_the_curve_and_cap() {
        let mut s = StatProgress { value: 10, xp: 0.0 };
        // 6.0 for 10 -> 11, 6.1 for 11 -> 12.
        assert_eq!(apply_stat_xp(&mut s, 12.5), 2);
        assert_eq!(s.value, 12);
        assert!((s.xp - 0.4).abs() < 1e-3);

        let mut near_cap = StatProgress {
            value: MAX_STAT - 1,
            xp: 0.0,
        };
        assert_eq!(apply_stat_xp(&mut near_cap, 1.0e9), 1);
        assert_eq!(near_cap.value, MAX_STAT);
        assert_eq!(near_cap.xp, 0.0);
        assert_eq!(apply_stat_xp(&mut near_cap, 50.0), 0);
    }

    #[test]
    fn character_level_from_best_skills() {
        let mut skills = Skills::default();
        assert_eq!(character_level(&skills), 1);

        skills.get_mut(SkillId("sword")).level = 10;
        // (10 + 1 + 1) / 3 = 4
        assert_eq!(character_level(&skills), 4);

        skills.get_mut(SkillId("light_armor")).level = 8;
        skills.get_mut(SkillId("foraging")).level = 6;
        skills.get_mut(SkillId("cooking")).level = 2; // not in the top 3
        // (10 + 8 + 6) / 3 = 8
        assert_eq!(character_level(&skills), 8);
    }

    #[test]
    fn repeated_sources_give_less() {
        assert_eq!(repeat_multiplier(0.0), 1.0);
        assert!(repeat_multiplier(10.0) < 0.7);
        assert_eq!(repeat_multiplier(1000.0), MIN_REPEAT_MULTIPLIER);
        assert_eq!(repeat_multiplier(f32::NAN), 1.0);

        let mut fatigue = XpFatigue::default();
        let enemy = Entity::from_raw_u32(7).unwrap();
        let first = fatigue.gain(enemy, 3);
        let second = fatigue.gain(enemy, 3);
        assert_eq!(first, 1.0);
        assert!(second < first);
        assert_eq!(fatigue.remembered_level(enemy), Some(3));
    }

    #[test]
    fn fatigue_fades_with_time() {
        let mut fatigue = XpFatigue::default();
        let enemy = Entity::from_raw_u32(7).unwrap();
        for _ in 0..20 {
            fatigue.gain(enemy, 1);
        }
        fatigue.decay(FATIGUE_HALF_LIFE_SECS);
        assert!((fatigue.sources[&enemy].fatigue - 10.0).abs() < 1e-3);
        fatigue.decay(FATIGUE_HALF_LIFE_SECS * 20.0);
        assert!(fatigue.sources.is_empty());
    }
}
