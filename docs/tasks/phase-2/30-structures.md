# Task 30: Structures (houses and other buildings)

**Touches:** `src/world_gen/` (footprints and placement), `src/core/grid.rs` (only if a
footprint needs a new `Terrain` or spawn kind), a new `src/content/structures.rs` (and the
definition type in `core` if needed), `assets/models/kaykit/` (copied buildings),
`assets/models/LICENSES.md`, `examples/world_gen_demo.rs`.
**Round:** 4, after task 23. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and task 23's
report first.

## Goal
Put buildings on the floors: houses, a tavern, a market, a blacksmith, a well in the hub and the
cities; ruined houses and towers on normal floors. Floors should feel like places people lived.

## Open question (ask the owner before starting)
Decoration only (recommended for now: buildings block their points, NPCs stand at their doors),
or can players enter some (an interior, or the roof lifting off as in many isometric games)?

## Assets
KayKit Medieval Hexagon pack, `Assets/gltf/buildings/` (`neutral/` and one colour per faction:
homes, tavern, market, blacksmith, church, well, windmill, towers, walls, fences, bridges) and
`decoration/props/`, in
`/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`. They sit on
hex tiles; use the building models without the hex base (cut it off in a copy if it's part of the
mesh). Copy what you use, never edit the originals.

## Requirements
- A **structure definition** (content): model, footprint (radius or shape in metres), door side,
  which floors it can appear on (hub, city, normal biomes, depth range), and roles (tavern,
  shop, healer's house) that tie NPCs to buildings.
- **Placement:** world_gen reserves footprints (task 23 leaves room on hub and city floors) on
  flat walkable ground, marks the covered points as blocked (`Wall`-like for walking and sight),
  keeps the door side walkable, and never breaks `validate_floor`. Placement uses the floor's
  `RunRng` stream.
- **Cities and hub:** NPCs stand at their building's door (merchant at the market, tavern keeper
  at the tavern, healer, rune teacher). Stations (cauldron, rune desk) can sit next to buildings.
- **Normal floors:** ruined buildings (`building_destroyed`, scaffolding, broken walls) as room
  decoration, by biome.
- **Looks:** buildings take the biome palette where it makes sense (task 24), and the fog of war
  hides them like other props.
- **Demo:** world_gen demo shows footprints; the game shows a city with its buildings.

## Done when
The hub and cities have buildings with their NPCs at the doors, normal floors have ruins, every
floor still passes validation, and the owner has seen screenshots.
