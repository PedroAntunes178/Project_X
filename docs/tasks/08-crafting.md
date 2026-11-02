# Task 8: Crafting (potions + cooking)

**Owns:** `src/crafting/`, `src/content/food.rs` (new; add it to `content/mod.rs`),
`examples/crafting_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy") first.

## Goal
Turn gathered ingredients into potions (cauldron) and food (campfire).

## Requirements
- A `RecipeDef` registry defined in this module (station, inputs, output, skill, min level),
  registered from this module. M1: 2–3 potion recipes, 2 food recipes (ingredients from task 3).
- Food items (`ItemKind::Food`) with long, mild status effects (e.g. "well fed": heal over time).
  Add statuses you need via a note to task 17, or reuse existing ones.
- On `FloorGenerated`, spawn `SpawnKind::Station` entities (`Model`, `Interactable`).
  `InteractIntent` on a station opens a simple recipe list (UI inside this module is fine).
- Crafting: pure `can_craft` / `craft` functions (unit tested), then `ItemGained` for the output,
  `SkillXpGained` (potion_making / cooking), and `PotionIdentified` for brewed potions.
- **Demo:** a station and a player with starter ingredients.

## Rune Ink
- Add the Rune Ink recipe (`content::items::RUNE_INK`, a material) at the cauldron; it gives
  Potion Making XP. The runes task spends it.

## Done when
Recipes consume inputs, produce outputs, give XP, and brewing identifies the potion type.
