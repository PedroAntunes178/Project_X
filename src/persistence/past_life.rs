//! The past-life record: how much XP the last character of a profile earned, so Past Knowledge
//! Orbs can give a little of it back in the next run. See `docs/design/progression.md`.
//!
//! Only this module *writes* it (on death). Phase 2 (`progression` + `effects`) reads it from
//! the active profile and draws from `remaining` / `stat_remaining`.

pub use crate::core::profiles::{PastLife, total_skill_xp, total_stat_xp};

use super::files::SaveFile;

impl SaveFile for PastLife {
    const VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::difficulty::PAST_LIFE_POOL_FRACTION;
    use crate::core::ids::{CharacterId, SkillId};
    use crate::core::skills::SkillProgress;
    use crate::core::skills::{Skills, xp_to_next_level};
    use crate::core::stats::{Stat, Stats, stat_xp_to_next_point};
    use crate::persistence::files::{from_ron, to_ron};

    fn sample() -> PastLife {
        let mut skills = Skills::default();
        skills
            .progress
            .insert(SkillId("foraging"), SkillProgress { level: 3, xp: 10.0 });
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
        // The pool holds 90% of what was earned.
        let foraging = xp_to_next_level(1) + xp_to_next_level(2) + 10.0;
        assert_eq!(
            life.skill_xp[&SkillId("foraging")],
            foraging * PAST_LIFE_POOL_FRACTION
        );
        assert!(!life.skill_xp.contains_key(&SkillId("sword")));
        assert_eq!(life.remaining, life.skill_xp);
        assert_eq!(life.stat_xp.len(), 2); // Strength (trained) and Magic (leftover XP)
        assert_eq!(life.stat_xp[&Stat::Magic], 2.5 * PAST_LIFE_POOL_FRACTION);
        assert_eq!(life.stat_remaining, life.stat_xp);
        assert!(!life.is_exhausted());
    }

    /// Co-op: every player's life goes into one joint pool.
    #[test]
    fn merged_lives_add_up() {
        let one = sample();
        let mut other = sample();
        other.depth_reached = 9;
        other.remaining.insert(SkillId("foraging"), 1.0);
        other.stat_xp.insert(Stat::Agility, 4.0);
        other.stat_remaining.insert(Stat::Agility, 4.0);

        let mut joint = one.clone();
        joint.merge(&other);
        assert_eq!(joint.depth_reached, 9);
        let foraging = SkillId("foraging");
        assert_eq!(joint.skill_xp[&foraging], 2.0 * one.skill_xp[&foraging]);
        assert_eq!(joint.remaining[&foraging], one.remaining[&foraging] + 1.0);
        assert_eq!(joint.stat_xp[&Stat::Agility], 4.0);
        assert_eq!(joint.stat_xp[&Stat::Magic], 2.0 * one.stat_xp[&Stat::Magic]);
    }

    #[test]
    fn round_trip() {
        let life = sample();
        let text = to_ron(&life).unwrap();
        assert_eq!(from_ron::<PastLife>(&text).unwrap(), life);
    }
}
