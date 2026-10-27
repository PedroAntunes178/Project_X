# Task 8: Crafting

Owns: `src/crafting/`, `examples/crafting_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Recipes and crafting stations so resources become gear and potions.

## Requirements
- Recipe table: `CopperIngot` (2 CopperOre), `HealthPotion` (2 Herb, Alchemy), `LeatherArmor` (3 Hide, Crafting),
  plus "Enhance weapon" (Wood + CopperIngot) that raises a `WeaponLevel` component defined in this module.
- Pure function `can_craft(&Inventory, &Recipe)` and `craft(&mut Inventory, &Recipe)` (unit tested;
  use the `Inventory` fields directly — keep it simple, the inventory module will provide richer helpers later).
- `CraftingStation` component + spawn helper (anvil/cauldron look). `InteractIntent` near a station opens a
  simple list (or, for now, crafts the first craftable recipe with number keys 1-4).
- Crafting writes `ItemGained` for the output and `SkillXpGained` (Crafting/Alchemy).
- Demo: a station and a player with starter resources.

## Done when
Recipes consume inputs, produce outputs and XP; tests cover missing ingredients.
