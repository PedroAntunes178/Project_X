# Task 5: Skills & progression

Owns: `src/progression/`, `examples/progression_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Learn-by-doing progression: XP messages raise skills, skills improve the character.

## Requirements
- Pure function `apply_xp(&mut SkillProgress, amount) -> levels_gained` using `skills::xp_to_next_level`,
  handling multiple level-ups at once (unit tested).
- System reading `SkillXpGained`, updating the entity's `Skills`, and writing `SkillLeveledUp`.
- Character `Level` derived from skills (e.g. average or sum of skill levels / N) and kept up to date.
- Public helper functions other modules use for bonuses, e.g. `harvest_speed_multiplier(level)`,
  `damage_multiplier(level)`, `craft_quality_bonus(level)`. Keep formulas here, documented.
- Demo: keys that grant XP to different skills and print levels.

## Done when
Tests pass for the curve and multi-level-ups; the demo shows levels rising and `SkillLeveledUp` firing.
