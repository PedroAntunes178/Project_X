//! Character stats (Strength, Toughness, Agility, Dexterity, Magic) and requirements.
//!
//! Stats grow from use, like Danmachi's *Status*: melee hits train Strength, taking damage trains
//! Toughness, and so on. Each stat is a value from 0 to 999 shown with a grade (I .. S).
//!
//! The *effective* value of a stat = trained + gear bonuses + status bonuses. Requirements on
//! items and abilities are checked against the effective value, continuously: drinking a strength
//! potion can unlock a technique, and when the potion wears off, the technique is greyed out again.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::{RaceId, SkillId};
use super::skills::Skills;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum Stat {
    /// Melee damage, carrying capacity. Grows from melee hits and carrying heavy loads.
    Strength,
    /// Max health, damage reduction. Grows from taking damage.
    Toughness,
    /// Move and attack speed. Grows from dodging and moving in combat.
    Agility,
    /// Projectile/throw accuracy and range, critical hits. Grows from ranged hits and throwing.
    Dexterity,
    /// Spell power, shorter spell cooldowns. Grows from casting.
    Magic,
}

impl Stat {
    pub const ALL: [Stat; 5] = [
        Stat::Strength,
        Stat::Toughness,
        Stat::Agility,
        Stat::Dexterity,
        Stat::Magic,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Stat::Strength => "Strength",
            Stat::Toughness => "Toughness",
            Stat::Agility => "Agility",
            Stat::Dexterity => "Dexterity",
            Stat::Magic => "Magic",
        }
    }
}

/// Highest value a stat can reach.
pub const MAX_STAT: u32 = 999;

#[derive(Debug, Clone, Copy, Default, PartialEq, Reflect, Serialize, Deserialize)]
pub struct StatProgress {
    pub value: u32,
    /// XP towards the next point.
    pub xp: f32,
}

/// A character's stats. Each part has one owner:
/// - `trained`: the `progression` module (grows from use, resets each run);
/// - `gear`: the `inventory` module (bonuses from equipped items whose requirements are met);
/// - `status`: the `effects` module (temporary boosts from potions and food).
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct Stats {
    pub trained: [StatProgress; 5],
    pub gear: [f32; 5],
    pub status: [f32; 5],
}

impl Stats {
    /// Starting stats, e.g. from `CharacterDef::starting_stats`.
    pub fn new(starting: [u32; 5]) -> Self {
        Self {
            trained: starting.map(|value| StatProgress { value, xp: 0.0 }),
            ..default()
        }
    }

    pub fn trained(&self, stat: Stat) -> u32 {
        self.trained[stat.index()].value
    }

    /// Trained value plus all current bonuses. Use this for gameplay and requirements.
    pub fn effective(&self, stat: Stat) -> f32 {
        let i = stat.index();
        self.trained[i].value as f32 + self.gear[i] + self.status[i]
    }
}

/// Grade letter for a stat value: I (0-99), H, G, F, E, D, C, B, A, S (900+).
pub fn grade(value: u32) -> char {
    const GRADES: [char; 10] = ['I', 'H', 'G', 'F', 'E', 'D', 'C', 'B', 'A', 'S'];
    GRADES[(value / 100).min(9) as usize]
}

/// XP needed for the next stat point at `value`.
pub fn stat_xp_to_next_point(value: u32) -> f32 {
    5.0 + value as f32 * 0.1
}

/// Base carrying capacity (weight units, roughly kg) without a backpack.
pub const BASE_CARRY_CAPACITY: f32 = 10.0;
/// Carrying up to this multiple of capacity makes you encumbered (slower); beyond it you can't
/// pick anything up.
pub const ENCUMBERED_LIMIT: f32 = 1.5;
/// Movement speed multiplier while `Encumbered`.
pub const ENCUMBERED_SPEED_MULTIPLIER: f32 = 0.6;

/// Total carrying capacity from effective Strength and the equipped backpack's capacity.
pub fn carry_capacity(strength: f32, backpack_capacity: f32) -> f32 {
    BASE_CARRY_CAPACITY + strength * 0.1 + backpack_capacity
}

/// Something an item or ability needs before it works.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Requirement {
    /// Effective stat at least this value.
    Stat(Stat, u32),
    /// Skill at least this level.
    Skill(SkillId, u32),
    /// Only this race can use it (rare special racial items; normal armor fits every race).
    Race(RaceId),
}

impl Requirement {
    /// Checks the requirement without knowing the race: race requirements count as unmet.
    /// Prefer `is_met_for` when the entity's `Race` is known.
    pub fn is_met(&self, stats: &Stats, skills: &Skills) -> bool {
        self.is_met_for(stats, skills, None)
    }

    pub fn is_met_for(&self, stats: &Stats, skills: &Skills, race: Option<RaceId>) -> bool {
        match *self {
            Requirement::Stat(stat, min) => stats.effective(stat) >= min as f32,
            Requirement::Skill(skill, min) => skills.level(skill) >= min,
            Requirement::Race(needed) => race == Some(needed),
        }
    }
}

/// True if every requirement is met right now. Race requirements count as unmet: use
/// `requirements_met_for` when the entity's `Race` is known.
pub fn requirements_met(requirements: &[Requirement], stats: &Stats, skills: &Skills) -> bool {
    requirements_met_for(requirements, stats, skills, None)
}

/// True if every requirement is met right now by an entity of `race`.
pub fn requirements_met_for(
    requirements: &[Requirement],
    stats: &Stats,
    skills: &Skills,
    race: Option<RaceId>,
) -> bool {
    requirements
        .iter()
        .all(|r| r.is_met_for(stats, skills, race))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_requirements_need_the_race() {
        let (stats, skills) = (Stats::new([10; 5]), Skills::default());
        let elves_only = [Requirement::Race(RaceId("elf"))];
        assert!(!requirements_met(&elves_only, &stats, &skills));
        assert!(!requirements_met_for(
            &elves_only,
            &stats,
            &skills,
            Some(RaceId("human"))
        ));
        assert!(requirements_met_for(
            &elves_only,
            &stats,
            &skills,
            Some(RaceId("elf"))
        ));
    }

    #[test]
    fn grades() {
        assert_eq!(grade(0), 'I');
        assert_eq!(grade(412), 'E');
        assert_eq!(grade(999), 'S');
    }

    #[test]
    fn temporary_boosts_count_for_requirements() {
        let mut stats = Stats::new([10; 5]);
        let skills = Skills::default();
        let needs = [Requirement::Stat(Stat::Strength, 15)];
        assert!(!requirements_met(&needs, &stats, &skills));
        stats.status[Stat::Strength.index()] = 5.0;
        assert!(requirements_met(&needs, &stats, &skills));
        stats.status[Stat::Strength.index()] = 0.0;
        assert!(!requirements_met(&needs, &stats, &skills));
    }
}
