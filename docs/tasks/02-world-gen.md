# Task 2: Floor generation

Owns: `src/world_gen/`, `examples/world_gen_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Generate a random, seeded floor each time the player enters a run or descends.

## Requirements
- Pure generation function (no ECS) `generate_floor(rng, depth) -> FloorLayout` with a tile grid
  (`Floor`, `Wall`), size from `difficulty::floor_size(depth)`. Use rooms-and-corridors or cellular-automata caves.
- Two biomes (e.g. Forest, Caverns) chosen per floor from the RNG; biome affects colors and
  which resource spawn points are produced.
- `FloorLayout` includes spawn points: player start, stairs, resource nodes (with `NodeKind`), enemies.
  All floor tiles must be reachable from the player start (test it with a flood fill).
- Store the layout as a `Resource` so other modules can check walkability (`is_walkable(IVec2)`).
- On `OnEnter(AppState::InRun)` and on `DescendRequested`: despawn the old floor, increase `RunState.depth`
  on descend, generate, spawn tile meshes + `Stairs`, then write `FloorGenerated`.
- Unit tests: same seed + depth ⇒ identical layout; different seed ⇒ different layout; reachability.
- Demo: free-flying or top-down camera; press `R` to regenerate with a new seed, `N` to descend.

## Done when
Floors look varied, are always connected, and are deterministic per seed.
