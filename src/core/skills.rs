//! Learn-by-doing skills: every action trains the skill it uses.
//! Skills are adventurer skills (foraging, potion making, runes, weapon/armor proficiency),
//! not professions like woodcutting or mining.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::SkillId;
use super::registry::Definition;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillCategory {
    /// Foraging.
    Gathering,
    /// Potion making, cooking.
    Crafting,
    /// Rune reading, rune inscribing.
    Runes,
    /// Weapon families (sword, staff) and armor classes (light, heavy).
    Proficiency,
}

#[derive(Debug, Clone)]
pub struct SkillDef {
    pub id: SkillId,
    pub name: &'static str,
    pub category: SkillCategory,
}

impl Definition for SkillDef {
    type Id = SkillId;
    fn id(&self) -> SkillId {
        self.id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect, Serialize, Deserialize)]
pub struct SkillProgress {
    pub level: u32,
    /// XP towards the next level (keeps the leftover on level-up).
    pub xp: f32,
}

impl Default for SkillProgress {
    fn default() -> Self {
        Self { level: 1, xp: 0.0 }
    }
}

/// Skill levels of a character. Skills not in the map are level 1 with 0 XP.
/// The `progression` module applies XP and level-ups.
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct Skills {
    pub progress: HashMap<SkillId, SkillProgress>,
}

impl Skills {
    pub fn get(&self, skill: SkillId) -> SkillProgress {
        self.progress.get(&skill).copied().unwrap_or_default()
    }

    pub fn get_mut(&mut self, skill: SkillId) -> &mut SkillProgress {
        self.progress.entry(skill).or_default()
    }

    pub fn level(&self, skill: SkillId) -> u32 {
        self.get(skill).level
    }
}

/// Highest skill level.
pub const MAX_SKILL_LEVEL: u32 = 99;

/// XP needed to go from `level` to `level + 1`.
pub fn xp_to_next_level(level: u32) -> f32 {
    50.0 * (level as f32).powf(1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_curve_grows() {
        assert_eq!(xp_to_next_level(1), 50.0);
        assert!(xp_to_next_level(10) > xp_to_next_level(9));
    }

    #[test]
    fn unknown_skills_start_at_level_one() {
        assert_eq!(Skills::default().level(SkillId("foraging")), 1);
    }
}
