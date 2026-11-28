# Task 38: 3D models for gatherables, campfire, chests, keys and doors

**Touches:** `assets/models/` (new `.blend`/`.glb` files and copied KayKit models in
`assets/models/kaykit/`), `assets/models/LICENSES.md`, the model definitions in
`src/content/gatherables.rs`, `src/content/loot.rs` (chests, padlock, keys),
`src/content/items.rs` (only the keys' models), `src/content/stations.rs` (only the campfire),
`src/terrain/` (the door prop: closed and open), `src/chests/` (only if an opened door must stay
visible as an open door instead of disappearing), `tools/blender/` (a script if models are built
or recoloured there), `examples/model_viewer.rs`, `docs/design/game-design.md` ("Art").
**Round:** 3, after task 24 (biome palettes, merged) and after task 25 (it runs alone, one task
at a time). Read `CLAUDE.md`, `docs/tasks/phase-2/README.md`, `docs/design/rigs.md` (the
`Single` template and the chest lid), task 24's palette (`Palette` in `src/core/biomes.rs`) and
`docs/design/game-design.md` ("Art") first.

## Goal
The things a player looks for on every floor get real low-poly models instead of placeholder
shapes, coloured so they read well on every biome palette:
- **gatherables:** a plant or herb, a mushroom, an ore or rock node, a tree or bush;
- **a campfire** (the cooking station);
- **a chest** (normal and gold, closed and emptied) with a lid that still opens;
- **keys** for chests and doors (Iron Key, Gold Key; the padlock on locked doors);
- **doors:** the locked door, and the **open door** it becomes once unlocked.

## Decided (owner, 28 Nov 2026)
- This task comes **after the colour palettes** (task 24): models take their colours from the
  biome palette where it makes sense (wood, foliage, stone, accent), so a bush is frost-blue in
  Frost Caverns and green in Verdant Ruins.
- **KayKit models may be used** (copied into `assets/models/kaykit/`, never edited in place,
  listed in `LICENSES.md`). Where nothing in KayKit fits, model it in Blender in the same
  low-poly style.
- Task 35 (KayKit props) no longer covers these objects; it keeps items in hand, loot looks,
  the other stations, stairs and decoration.

## Candidates in KayKit
In `/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`
(read-only; the folder is gitignored, read it from the main checkout):
- **Plants:** Forest Nature Pack (`Bush_*`, grass, flowers; each in 8 colour variants), Mixed Bag 1
  (`flax_flower_A/B`), Medieval Hexagon (`waterplant_*`).
- **Mushrooms:** Mystery Monthly Series 5 (`Mushroom`, `Basket_Mushrooms`), Restaurant Bits
  (`food_ingredient_mushroom`).
- **Ore and rock nodes:** Dungeon Pack (`rocks`, `rocks_gold`, `rocks_decorated`, `rocks_small`),
  Medieval Hexagon (`rock_single_A`–`E`), Resource Bits (look for ore and gem pieces).
- **Trees and bushes:** Forest Nature Pack, Medieval Hexagon (`tree_single_A/B`, `_cut`),
  Halloween Bits (`tree_dead_*`, pines), City Builder Bits (`tree_A`–`E`).
- **Campfire:** Mystery Monthly Series 5 (`Campfire_Base`, `Campfire_Logs`), Resource Bits and
  Series 4 logs.
- **Chests:** Dungeon Pack (`chest`, `chest_gold`, `chest_large*`, `chest_mimic`), Resource Bits
  (`Gems_Chest`, `Gems_Chest_Empty`).
- **Keys:** Dungeon Pack (`key`, `key_gold`, `keyring`), RPG Tools Bits (`key_A`–`C`).
- **Doors:** Dungeon Pack (`wall_doorway*`), Prototype Bits (`Door_A`, `Door_B`), Restaurant
  Bits (`door_A/B`), Halloween Bits (`wooden_gate`).

## Requirements
- **Gatherables:** every registered gatherable (`src/content/gatherables.rs`: Moss Herb, Sunberry
  Bush, Ruinshade Mushroom, Frost Berry Bush, Pale Cap Mushroom, Glimmer Lichen) gets a model of
  its kind, and plants of the same kind differ enough to tell apart (shape or colour).
  Today no gatherable is an **ore node** or a **tree**: make those two models anyway, and
  propose to the owner whether they become gatherables (which item they give, which biomes)
  or stay decoration. Don't add items or recipes without the owner's OK.
- **Gathering still reads:** a gathered plant still disappears or shrinks as today, and
  task 37's gathering clips (dig, chop, pick up) still match the model (tall tree → chop,
  low herb → dig or pick up).
- **Campfire:** logs and a fire that flickers (a cosmetic light or an emissive material, using
  the palette's `light` colour), lit when the station is usable.
- **Chests:** normal, gold, and their emptied looks. The lid stays a separate part named as
  `animation::api::LID_PART` expects, so the opening animation keeps working. The gold chest
  must be told apart from the normal one at a glance (task 21 made a Gold Key always appear with
  it).
- **Keys:** the Iron Key and the Gold Key as items (inventory icon, on the ground as loot) and
  the padlock on locked doors. Scale them to the new characters (task 28).
- **Doors:** the locked door fits the wall gap the terrain mesher gives it (today `Prop::Door`
  in `src/terrain/mesher.rs`). When it is unlocked, it shows as an **open door** (swung against
  the wall or a door frame left standing) instead of vanishing, and the passage stays walkable.
  Opened doors are remembered across a floor revisit (`FloorMemory::opened_points`), so the
  open look must come back too. Task 30 (structures) will reuse these doors for buildings: keep
  them easy to place.
- **Colours:** check each model on Verdant Ruins, Frost Caverns and the Tower Arena. KayKit
  models colour from a shared palette texture; recolour or tint them with the biome palette where
  it helps them read (e.g. foliage), and keep important objects (chests, keys, doors) readable
  everywhere.
- **Pivots and scale:** origin at the base, facing +Z, sized against the converted characters.
- **Fallback:** keep the placeholder shape as the fallback when a glTF fails to load (the `art`
  module already does this).
- `model_viewer` shows every new model; `first_floor` and all tests still pass.

## Checkpoint
Show the owner screenshots of the models on each biome (in `model_viewer` and on a real floor)
and propose the ore node and tree question **before polishing**, then wait for the answer.

## Done when
The gatherables, campfire, chests, keys, padlock and doors (closed and open) use real models
that read on every biome, opened doors stay visibly open, the chest lid still opens, the owner
has approved the screenshots, and every copied KayKit file is in `LICENSES.md`.
