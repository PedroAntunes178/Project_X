# Task 2: Floor layout

**Owns:** `src/world_gen/`, `src/content/biomes.rs`, `examples/world_gen_demo.rs`.
**Round:** 2. Read `CLAUDE.md` and `docs/design/game-design.md` ("Tower structure", "Floor shape
and look", "Exploration") first. Study `core/grid.rs`, `core/tower.rs` and
`examples/terrain_prototype.rs` (the grid distortion and heights there are your starting point).

## Goal
Build every floor's *gameplay* shape from the seed and the run's `TowerPlan`: the distorted grid,
heights and terrain on its points, and where everything spawns. Turning it into 3D meshes is task
18 (`terrain/`); you only produce data.

## Requirements
- Function `generate_floor(world: &World, rng: &RunRng, plan: &TowerPlan, depth: u32) -> FloorGrid`,
  registered as `FloorGenerator(generate_floor)` so `core` validates every floor of a new seed.
  Use the `World` only to *read* content (registries: biomes, habitats, arenas), and
  `rng.for_floor(depth, "...")` streams for all randomness: same seed, same floor.
- **Grid:** start from `FloorGrid::lattice` (size from `difficulty::floor_size`), distort the points
  (smooth warp + jitter + relaxation, as in the prototype; keep every quad convex), then `finish()`.
- **Layout on points** (height level + `Terrain`), by `FloorKind`:
  - **Hub (0):** fixed hand-made layout: greeter NPC, cauldron, rune desk, campfire, a few passive
    critters, stairs (`Terrain::StairsDown`; the chests task locks them with the Tower Key).
  - **Normal:** a floating island (`Terrain::Void` around it) split into **zones** (see below),
    with terraces (height levels), `Ramp` points connecting levels, `Wall` points for ruins or rock
    pillars. Make the layout readable: clear paths between zones, plateaus worth climbing.
    If the plan gives the floor a `mini_boss`, spawn it in one of the zones (not the start zone),
    among the floor's other monsters.
  - **City:** a calmer, mostly flat island from hand-made templates with random stall placement:
    NPC spawns (`"merchant"`, `"healer"`, `"rune_teacher"`, `"tavern_keeper"`), city stations.
  - **Boss:** stamp the boss's hand-designed arena (`Registry<ArenaDef>`, parse with
    `ArenaLayout::parse`) onto the floor, place the boss at its `B`, and generate a procedural
    approach (zones, as on normal floors) from the player start to the arena's entrances (`E`).
    Fall back to a simple round arena if a boss has none. The final floor has no stairs down.
- **Spawns** (`FloorGrid::spawns`, on walkable points): player start, stairs, monsters and
  gatherables from habitats (`monsters_for`, `gatherables_for` with the floor's biome and depth),
  chests, Iron Keys for locked rooms, field stations (see "Stations").
- **Zones and barriers:** split normal floors (and boss approaches) into 3–6 zones and draw the
  biome's `BiomeDef::barrier` along their borders:
  - `River`: `Terrain::Liquid` channels, crossed by `Bridge` or `ShallowLiquid` fords;
  - `Wall`: `Terrain::Wall` ridges, crossed by gaps;
  - `Cliff`: height jumps of 2+ levels, crossed by `Ramp`s (one level at a time);
  - `Chasm`: `Terrain::Void` gaps, crossed by `Bridge`s.

  Connect zones with crossings along a spanning tree plus a few extra loops.
- **Secrets:** a locked room is a zone whose only crossing is a `Terrain::LockedDoor` (with an
  Iron Key spawned elsewhere); a secret room is a zone whose only crossing is a
  `Terrain::SecretWall`.
- Everything must pass `core::grid::validate_floor` (stairs reachable without secrets/keys, every key
  reachable without its own door, cliffs only crossed by ramps, liquids only by bridges and fords). Unit test: 1,000 seeds × all floors.
- **ECS side:** on `OnEnter(AppState::InRun)`, `DescendRequested` and `TravelRequested`: despawn the
  old floor, update `RunState.depth` (and `last_city` on cities), generate, apply `FloorMemory`
  (opened doors / found secrets become `Ground`), insert the `FloorGrid` resource, spawn `Stairs`,
  then write `FloorGenerated`.
- **Demo:** draw the grid with gizmos (points coloured by terrain, lines per height), `R` = new seed,
  `N` = next floor, shows floor kind + biome. No meshes needed.

## Stations
- Hub and cities: `SpawnKind::Station { kind, quality: StationQuality::City }` for a cauldron
  and a rune desk (hub also a campfire).
- Normal floors: roll `difficulty::FIELD_RUNE_STONE_CHANCE` and `FIELD_CAULDRON_CHANCE`
  separately (with a `for_floor` stream) for `StationQuality::Field` stations; prefer side areas
  and secret rooms. Campfires may appear on any floor.

## Per-biome generation rules
- Every biome has `BiomeDef::layout` (`core::biomes::LayoutRules`): a `generator` style name plus
  parameters (zones, passage width, height levels, liquid, chasms, obstacles, ramps, secret and
  locked zone chances, props). Use `layout.at_depth(depth)` so hazards grow with depth.
- Implement the styles the content names: `"ruins"` (rooms of broken walls on terraces, ponds),
  `"caverns"` (cellular-automata caves, icy pools, chasms, high cliffs, few ramps) and `"arena"`
  (one open zone ringed by the abyss, for the Tower Arena). Keep the shared steps (grid,
  barriers, crossings, spawns, stairs, secrets, fairness) common; a style only changes how zones
  and heights are shaped. Unknown style names fall back to `"ruins"` with a warning.
- Every parameter must visibly change the result (e.g. more `liquid` = more ponds), and every
  style must pass `validate_floor`: test 500 seeds per biome style, and that two biomes generated
  from the same seed look different (e.g. share of walls vs liquid vs chasm points).
- Demo: a key to cycle the biome of the shown floor.

## Done when
Floors are varied, deterministic per seed, always pass validation, and cities/boss floors are
recognisable in the demo.
