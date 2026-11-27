# Task 22: Hex-derived grid

**Touches:** `src/core/grid.rs` (new grid builder, keep the API), `src/world_gen/` (the grid step
and the canvas → grid conversion only), `src/terrain/` (anything that assumes a square
lattice), `src/map/` (tests and raster only if needed), `examples/terrain_prototype.rs`,
`docs/design/game-design.md` ("Floor shape and look").
**Round:** 1. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md`, the Phase 1 briefs for tasks 2
and 18, and `src/core/grid.rs` first.

## Goal
Replace the distorted square lattice with **Townscaper's grid**: irregular four-sided cells
derived from a hexagon, so floors stop looking like a warped chessboard. Terrain stays drawn per
quad with the same marching-squares blocks, and gameplay keeps using the same `FloorGrid` API.

## How the grid is built
1. **Hexagon of triangles:** a large hexagon (radius in rings from `difficulty::floor_size`) on a
   triangular lattice: points in rings, every three neighbouring points form a triangle.
2. **Merge pairs:** remove random edges between two triangles to merge them into quads (seeded
   `RunRng` stream, e.g. `for_floor(depth, "grid")`). A few triangles stay unmerged.
3. **Subdivide everything into quads:** each quad becomes 4 quads (split at edge midpoints and
   its centre), each leftover triangle becomes 3 quads. Now *every* cell is a quad.
4. **Relax:** move inner points towards the average of their neighbours a few times (keep the
   outer ring fixed), so the quads become evenly sized; keep every quad convex.
5. Points end up with 3 to 6 neighbours. Fill `points`, `neighbors`, `quads` and call `finish()`.

Reference: Oskar Stålberg's talks and posts on Townscaper's irregular grid.

## Requirements
- `FloorGrid::hex_quads(depth, rings, rng)` (name it as you like) next to `FloorGrid::lattice`.
  Keep `lattice` for tests and the arena; nothing outside `world_gen` and tests may rely on
  lattice numbering.
- **Spacing:** keep about the same distance between points as today (≈2 m), so movement, reach
  and monster sizes stay right.
- **Island outline:** the hexagon is only the *canvas*; the island inside it is still decided by
  the generator (Void points around), so floors don't look hexagonal.
- **World gen keeps working:** today generators paint on a lattice `Canvas` whose point `i`
  *is* grid point `i`. Change the last step instead of the generators: paint on the canvas as a
  raster in world space, build the hex-derived grid, then give each grid point the terrain and
  height of the canvas cell under it, and move every spawn to the nearest suitable point.
  Thin features (one-point walls, bridges, fords) must survive; repair crossings after
  sampling if a zone gets cut off. Every floor must still pass `validate_floor` (1,000 seeds
  test). Task 23 replaces the generators with ones that work on the graph directly.
- **Boss arenas** (`core::arena`, text layouts) are stamped the same way: by position.
- **Terrain:** check every place that assumes 4 neighbours or a lattice (chunking, WFC
  neighbour rules, the cliff/ramp rule at quad middles, `ground_height`); quads of any shape
  must mesh without gaps. Points with 3 or 5–6 neighbours are where problems will show.
- **A\* and line of sight:** diagonal moves across quads still work; paths look natural (no
  zig-zag along the grid).
- **Flat by default:** the user wants flat floors for now (task 23 sets the biomes), but heights
  must keep working on this grid, so test with heights too.
- **Debugging:** `cargo run --example terrain_prototype` and `world_gen_demo` show the new grid
  (gizmo lines per quad).

## Done when
Every floor of 1,000 seeds is built on the new grid and passes validation, the game and every
demo run, terrain meshes without gaps or overlaps, and a screenshot of the world_gen demo and of
a floor in the game shows organic, non-square cells. Show the owner the screenshots before
finishing.
