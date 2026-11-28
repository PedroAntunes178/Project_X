# Task 35: KayKit props and items

**Touches:** `assets/models/kaykit/` (copied models), `assets/models/LICENSES.md`, the model
definitions in `src/content/` (items, loot, stations other than the campfire, props, monsters'
held items), `src/terrain/` (only the prop list per terrain style),
`tools/blender/kaykit_to_rig.py` (only if props need a conversion step).
**Round:** 4, after task 28 (licenses file and folder conventions) and task 38 (gatherables,
campfire, chests, keys and doors already have models; this task doesn't redo them). Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md` and `docs/design/game-design.md` ("Art") first.

## Goal
Replace the placeholder props and items (cubes, cones, spheres) with KayKit models, so the floors
match the new characters.

## Assets
In `/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`:
- **Dungeon Pack:** `chest`, `chest_gold`, `chest_large`, `key`, `key_gold`, `keyring`,
  barrels, crates, `pillar`, `rubble_*`, `rocks*`, `stairs*`, `torch`, `coin*`, bottles.
- **Adventurers 2.0** (`Assets/`): swords, staffs, shields, axes, bows, potions, a spell book.
- **Fantasy Weapons Bits**, **RPG Tools Bits**, **Resource Bits** (ore, wood, herbs).
- **Forest Nature Pack:** trees, bushes, rocks, grass, flowers (gatherables and decoration).
- **Medieval Hexagon pack:** rocks, trees, hills (decoration).

## Requirements
- Go through every `ModelDef` that uses a placeholder shape and propose a KayKit model for it
  (a table in your report: our model → KayKit file). Ask the owner about anything unclear, then
  convert.
- **Items in hand:** weapons keep their origin at the grip and fit `HandRightSocket`; scale them
  to the new characters (task 28).
- **Loot on the ground** uses the item's own model (smaller), so a sword looks like a sword
  (playtest bug "is that a rock or an item?", task 21 also touches this: coordinate).
- **Stairs:** KayKit models. (Chests, keys, padlocks and doors are task 38's.)
- **Stations:** cauldron, rune desk, rune stone from KayKit pieces where possible (the campfire
  is task 38's).
- **Decoration:** rocks, trees, bushes and grass per biome as scenery (reuse task 38's ore node
  and tree models where they fit); terrain styles pick their props from the new list.
  Gatherables are task 38's.
- **Colours:** KayKit models colour from a palette texture; check how they look with the biome
  palettes (task 24) and keep them readable on every biome.
- **Licenses:** every copied file in `assets/models/LICENSES.md`.
- Keep the placeholder as the fallback when a glTF fails to load (the `art` module already does).

## Done when
No placeholder primitives remain for items, loot, stations and props (or the
report lists why one stays), `model_viewer` shows them all, and the owner has seen screenshots
of a floor and the inventory.
