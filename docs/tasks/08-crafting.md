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
- On `FloorGenerated`, spawn `SpawnKind::Station { kind: Cauldron | Campfire, quality }`
  entities (`Station`, `Model(content::stations::station_model(kind, quality))`, `Interactable`).
  The cauldron already uses `assets/models/cauldron.glb`. Field-quality cauldrons ("abandoned cauldron")
  give `difficulty::FIELD_STATION_XP_MULTIPLIER` XP.
  `InteractIntent` on a station opens a simple recipe list (UI inside this module is fine).
- Crafting: pure `can_craft` / `craft` functions (unit tested), then `ItemGained` for the output,
  `SkillXpGained` (potion_making / cooking), and `PotionIdentified` for brewed potions.
- **Demo:** a station and a player with starter ingredients.

## Rune Ink
- Add the Rune Ink recipe (`content::items::RUNE_INK`, a material) at the cauldron; it gives
  Potion Making XP. The runes task spends it.

## Windows
- Put `ModalWindow` on your recipe window's root. Don't open it while a hostile is within
  `STATION_HOSTILE_RADIUS` (show "You can't do that with enemies near").

## Failed brews
- Brewing rolls `brew_failure_chance` (progression). On failure the ingredients are used up and
  the output is `content::items::SPOILED_BREW` instead, with a clear message ("The brew turns
  murky…"). Write `PotionIdentified` for the Spoiled Brew too: you know what you made.

## Module APIs (round 3)
Messages, components and system sets that belong to one module now live in that module's
`api.rs`; `core` keeps the shared vocabulary. Read "Module APIs" in `CLAUDE.md` and put what
other modules need from yours in your own `api.rs`. `tests/module_boundaries.rs` checks that you
reach other modules only through `crate::<module>::api`.
- `PotionIdentified` is in `effects::api`. Stations still use `core::components::Station`.

## Done when
Recipes consume inputs, produce outputs, give XP, and brewing identifies the potion type.
