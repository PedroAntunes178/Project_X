# Task 5: Skills & progression

**Owns:** `src/progression/`, `src/content/skills.rs`, `examples/progression_demo.rs`.
**Round:** 1. Read `CLAUDE.md` and `docs/design/game-design.md` ("Skills") first.

## Goal
Learn-by-doing progression: XP messages raise skills, skills improve the character.

## Requirements
- Pure function `apply_xp(&mut SkillProgress, amount) -> levels_gained` using
  `skills::xp_to_next_level`, handling several level-ups at once (unit tested).
- System: `SkillXpGained` → update `Skills`, write `SkillLeveledUp`. Keep `Level` (character
  level) derived from skill levels (document the formula).
- Public bonus formulas used by other modules (documented, unit tested), e.g.
  `foraging_yield_bonus`, `potion_quality`, `cooking_quality`, `rune_reading_mishap_chance(level, tier)`,
  `inscribing_success`, `weapon_damage_multiplier(level)`, `armor_bonus(level)`.
- Proficiency XP: weapon proficiency from hits/kills, armor proficiency from damage taken while
  wearing that class (listen to `DamageDealt`).
- **Demo:** keys that grant XP to skills and print levels and bonuses.

## Done when
Tests pass for the curve, multi-level-ups and bonus formulas; level-ups fire messages.
