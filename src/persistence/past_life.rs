//! The past-life record: how much XP the last character of a profile earned, so Past Knowledge
//! Orbs can give a little of it back in the next run. See `docs/design/past-life.md`.
//!
//! Only this module *writes* it (on death). Phase 2 (`progression` + `effects`) reads it from
//! the active profile and draws from `remaining` / `stat_remaining`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::core::ids::{CharacterId, SkillId};
use crate::core::skills::{Skills, xp_to_next_level};
use crate::core::stats::{Stat, Stats, stat_xp_to_next_point};

use super::files::SaveFile;

/// The most recent life of a profile (replaces the previous one on every death).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastLife {
    pub character: CharacterId,
    pub depth_reached: u32,
    /// Total XP the past life earned in each skill (pool size, never changes).
    pub skill_xp: HashMap<SkillId, f32>,
    /// XP still available to recover per skill.
    pub remaining: HashMap<SkillId, f32>,
    /// Total stat XP earned per stat (pool size, never changes).
    pub stat_xp: HashMap<Stat, f32>,
    /// Stat XP still available to recover.
    pub stat_remaining: HashMap<Stat, f32>,
}

impl SaveFile for PastLife {
    const VERSION: u32 = 1;
}

impl PastLife {
    /// Builds the record from a character's final skills and stats.
    ///
    /// `starting_stats` are the values the character began the run with
    /// (`CharacterDef::starting_stats`): only what was trained *above* them counts as earned.
    /// Skills and stats with no XP earned are left out of the maps.
    pub fn from_character(
        character: CharacterId,
        depth_reached: u32,
        skills: &Skills,
        stats: &Stats,
        starting_stats: [u32; 5],
    ) -> Self {
        let skill_xp: HashMap<SkillId, f32> = skills
            .progress
            .iter()
            .map(|(&skill, progress)| (skill, total_skill_xp(progress.level, progress.xp)))
            .filter(|(_, xp)| *xp > 0.0)
            .collect();

        let stat_xp: HashMap<Stat, f32> = Stat::ALL
            .iter()
            .map(|&stat| {
                let progress = stats.trained[stat.index()];
                let xp =
                    total_stat_xp(starting_stats[stat.index()], progress.value, progress.xp);
                (stat, xp)
            })
            .filter(|(_, xp)| *xp > 0.0)
            .collect();

        Self {
            character,
            depth_reached,
            // At death nothing has been recovered yet: the pools start full.
            remaining: skill_xp.clone(),
            stat_remaining: stat_xp.clone(),
            skill_xp,
            stat_xp,
        }
    }

    /// True if there is nothing left for orbs to give.
    pub fn is_exhausted(&self) -> bool {
        self.remaining.values().all(|&xp| xp <= 0.0)
            && self.stat_remaining.values().all(|&xp| xp <= 0.0)
    }
}

/// Total XP spent to reach `level` (skills start at level 1) plus the leftover `xp`.
pub fn total_skill_xp(level: u32, xp: f32) -> f32 {
    let spent: f32 = (1..level.max(1)).map(xp_to_next_level).sum();
    spent + xp.max(0.0)
}

/// Total stat XP spent going from `start` to `value`, plus the leftover `xp`.
/// A stat below its starting value (shouldn't happen) counts as nothing earned.
pub fn total_stat_xp(start: u32, value: u32, xp: f32) -> f32 {
    let spent: f32 = (start..value).map(stat_xp_to_next_point).sum();
    spent + xp.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::skills::SkillProgress;
    use crate::persistence::files::{from_ron, to_ron};

    fn sample() -> PastLife {
        let mut skills = Skills::default();
        skills.progress.insert(
            SkillId("foraging"),
            SkillProgress {
                level: 3,
                xp: 10.0,
            },
        );
        // Level 1 with no XP: nothing earned, left out.
        skills
            .progress
            .insert(SkillId("sword"), SkillProgress::default());
        let mut stats = Stats::new([10; 5]);
        stats.trained[Stat::Strength.index()].value = 12;
        stats.trained[Stat::Magic.index()].xp = 2.5;
        PastLife::from_character(CharacterId("wanderer"), 7, &skills, &stats, [10; 5])
    }

    #[test]
    fn totals_count_every_level() {
        assert_eq!(total_skill_xp(1, 0.0), 0.0);
        assert_eq!(total_skill_xp(2, 5.0), xp_to_next_level(1) + 5.0);
        assert_eq!(
            total_stat_xp(10, 12, 1.0),
            stat_xp_to_next_point(10) + stat_xp_to_next_point(11) + 1.0
        );
        assert_eq!(total_stat_xp(10, 8, 0.0), 0.0);
    }

    #[test]
    fn built_from_character() {
        let life = sample();
        let foraging = xp_to_next_level(1) + xp_to_next_level(2) + 10.0;
        assert_eq!(life.skill_xp[&SkillId("foraging")], foraging);
        assert!(!life.skill_xp.contains_key(&SkillId("sword")));
        assert_eq!(life.remaining, life.skill_xp);
        assert_eq!(life.stat_xp.len(), 2); // Strength (trained) and Magic (leftover XP)
        assert_eq!(life.stat_xp[&Stat::Magic], 2.5);
        assert_eq!(life.stat_remaining, life.stat_xp);
        assert!(!life.is_exhausted());
    }

    #[test]
    fn round_trip() {
        let life = sample();
        let text = to_ron(&life).unwrap();
        assert_eq!(from_ron::<PastLife>(&text).unwrap(), life);
    }
}
