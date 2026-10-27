//! Learn-by-doing skills: every action trains the skill it uses.

use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum SkillKind {
    Woodcutting,
    Mining,
    Herbalism,
    Swords,
    Archery,
    Crafting,
    Alchemy,
}

impl SkillKind {
    pub const ALL: [SkillKind; 7] = [
        SkillKind::Woodcutting,
        SkillKind::Mining,
        SkillKind::Herbalism,
        SkillKind::Swords,
        SkillKind::Archery,
        SkillKind::Crafting,
        SkillKind::Alchemy,
    ];

    /// Index into `Skills::progress`.
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkillProgress {
    pub level: u32,
    /// XP towards the next level (resets to the leftover on level-up).
    pub xp: f32,
}

impl Default for SkillProgress {
    fn default() -> Self {
        Self { level: 1, xp: 0.0 }
    }
}

/// Skill levels of a character. The `progression` module applies XP and level-ups.
#[derive(Component, Debug, Clone, Default)]
pub struct Skills {
    pub progress: [SkillProgress; SkillKind::ALL.len()],
}

impl Skills {
    pub fn get(&self, skill: SkillKind) -> SkillProgress {
        self.progress[skill.index()]
    }

    pub fn get_mut(&mut self, skill: SkillKind) -> &mut SkillProgress {
        &mut self.progress[skill.index()]
    }

    pub fn level(&self, skill: SkillKind) -> u32 {
        self.get(skill).level
    }
}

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
    fn all_skills_start_at_level_one() {
        let skills = Skills::default();
        for skill in SkillKind::ALL {
            assert_eq!(skills.level(skill), 1);
        }
    }
}
