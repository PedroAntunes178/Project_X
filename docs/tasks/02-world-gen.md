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
- Pure function `generate_floor(rng: &RunRng, plan: &TowerPlan, depth: u32) -> FloorGrid` (no ECS),
  registered as `FloorGenerator(generate_floor)` so `core` validates every floor of a new seed.
  Use `rng.for_floor(depth, "...")` streams only.
- **Grid:** start from `FloorGrid::lattice` (size from `difficulty::floor_size`), distort the points
  (smooth warp + jitter + relaxation, as in the prototype; keep every quad convex), then `finish()`.
- **Layout on points** (height level + `Terrain`), by `FloorKind`:
  - **Hub (0):** fixed hand-made layout: greeter NPC, cauldron, rune desk, campfire, a few passive
    critters, stairs (`Terrain::StairsDown`; the chests task locks them with the Tower Key).
  - **Normal / MiniBoss:** a floating island (`Terrain::Void` around it) with terraces (height
    levels), cliffs, `Ramp` points connecting levels, some water and chasms, `Wall` points for
    ruins or rock pillars. Make the layout readable: clear paths between areas, plateaus worth
    climbing. Mini-boss floors spawn the plan's boss in a clearing.
  - **City:** a calmer, mostly flat island from hand-made templates with random stall placement:
    NPC spawns (`"merchant"`, `"healer"`, `"rune_teacher"`, `"tavern_keeper"`), city stations.
  - **Boss:** an arena with the plan's boss. The final floor has no stairs down.
- **Spawns** (`FloorGrid::spawns`, on walkable points): player start, stairs, monsters and
  gatherables from habitats (`monsters_for`, `gatherables_for` with the floor's biome and depth),
  chests, Iron Keys for locked rooms, field stations (see "Stations").
- **Secrets:** optional secret rooms (`Terrain::SecretWall` entrance) and locked rooms
  (`Terrain::LockedDoor` + an Iron Key spawn elsewhere).
- Everything must pass `core::grid::validate_floor` (stairs reachable without secrets/keys, every key
  reachable without its own door, cliffs only crossed by ramps). Unit test: 1,000 seeds × all floors.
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

## Done when
Floors are varied, deterministic per seed, always pass validation, and cities/boss floors are
recognisable in the demo.
