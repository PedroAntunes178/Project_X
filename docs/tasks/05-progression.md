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

## Stats
- `StatXpGained` → `Stats::trained` using `stats::stat_xp_to_next_point`, capped at `MAX_STAT`.
  Diminishing returns per source (e.g. less XP from the same weak enemy over and over), and
  `difficulty::xp_scale` where a source level exists.
- Listen to `DamageDealt` yourself for Toughness (damage taken). Other modules send
  `StatXpGained` for their actions (combat: Strength/Dexterity, runes/combat: Magic,
  effects: Dexterity for throws, player: Agility).
- Stat formulas (documented, tested): max health from Toughness, damage reduction from
  Toughness, move/attack speed from Agility, melee damage from Strength, spell power and
  cooldown reduction from Magic, accuracy/crits from Dexterity.
- `rune_ink_cost(ability_tier, rune_inscribing_level) -> u32` (minimum 1) and
  `blind_inscribe_chances(tier, rune_reading, rune_inscribing)`.

## Brewing
- `brew_failure_chance(potion_making_level, recipe_tier) -> f32` (documented, tested).

## Done when
Tests pass for the curve, multi-level-ups and bonus formulas; level-ups fire messages.
