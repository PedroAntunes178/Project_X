# Task 2: Floor generation

**Owns:** `src/world_gen/`, `src/content/biomes.rs`, `examples/world_gen_demo.rs`.
**Round:** 2. Read `CLAUDE.md` and `docs/design/game-design.md` ("Tower structure",
"Exploration") first. Study `core/tower.rs` and `core/grid.rs`.

## Goal
Build every floor of the tower from the seed and the run's `TowerPlan`.

## Requirements
- Pure function `generate_floor(rng: &RunRng, plan: &TowerPlan, depth: u32) -> FloorGrid`
  (no ECS), registered as `FloorGenerator(generate_floor)` resource so `core` validates every
  floor of a new seed. Use `rng.for_floor(depth, "...")` streams only.
- By `FloorKind`:
  - **Hub (0):** fixed hand-made layout: greeter NPC, cauldron, rune desk, campfire, a few
    passive critters, stairs (`Stairs` needs the Tower Key; chests task handles the lock).
  - **Normal / MiniBoss:** rooms and corridors (or caves), size from `difficulty::floor_size`.
    Spawns from habitats: `core::monsters::monsters_for(registry, biome, depth, ranks)` and
    `core::biomes::gatherables_for(...)` give weighted spawn tables; plus chests.
    Optional **secret rooms** (`Tile::SecretWall` entrance) and **locked rooms**
    (`Tile::LockedDoor` + an Iron Key spawn elsewhere). Mini-boss floors spawn the plan's boss.
  - **City:** hand-made template(s) with random stall placement: NPC spawns (`"merchant"`,
    `"healer"`, `"rune_teacher"`, `"tavern_keeper"`), cauldron, rune desk. No monsters.
  - **Boss:** an arena with the plan's boss; ominous-looking stairs on the floor *above*
    (mark them, e.g. a `BossStairs` component). The final floor has no stairs down.
- Everything must pass `core::grid::validate_floor` (stairs reachable without secrets/keys,
  every key reachable without its own door). Unit test: 1,000 seeds × all floors pass.
- **ECS side:** on `OnEnter(AppState::InRun)`, `DescendRequested` and `TravelRequested`:
  despawn the old floor, update `RunState.depth` (and `last_city` on cities), generate, insert
  the `FloorGrid` resource, spawn tile meshes (biome colors) and `Stairs`, apply `FloorMemory`
  (opened doors/secrets), then write `FloorGenerated`.
- Biome definitions only describe looks and depth limits; what lives there comes from
  habitats. The plan already picks each boss floor's biome (boss's habitat, or the
  `arena_only` Tower Arena) and foreshadows it on the floors before.
- **Demo:** top-down view; `R` = new seed, `N` = next floor, shows floor kind + biome.

## Stations
- Hub and cities: `SpawnKind::Station { kind, quality: StationQuality::City }` for a cauldron
  and a rune desk (hub also a campfire).
- Normal floors: roll `difficulty::FIELD_RUNE_STONE_CHANCE` and `FIELD_CAULDRON_CHANCE`
  separately (with a `for_floor` stream) for `StationQuality::Field` stations; prefer side rooms
  and secret rooms. Campfires may appear on any floor.

## Done when
Floors are varied, deterministic per seed, always pass validation, and cities/boss floors look
distinct.
