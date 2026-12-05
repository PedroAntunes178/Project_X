# Task 40: Terrain v3: islands from noise

**Touches:**
- `src/world_gen/` (land, noise, layout, walkways, normal, city and boss floors, tests);
- `src/core/biomes.rs` (layout rules) and the `layout` part of `src/content/biomes.rs`;
- `src/core/grid.rs`, only if a terrain kind is missing;
- `examples/world_gen_demo.rs`, and a new `examples/terrain_noise.rs` (stage A);
- `Cargo.toml`, only if a noise crate is added (say so in the report);
- docs: `docs/design/floors.md`.

**After:** — **Round:** 1 (stage A), 2 (stage B).

**Read first:**
- `CLAUDE.md`, and `docs/tasks/phase-3/README.md` (the rules);
- `docs/design/floors.md` and `docs/design/tower.md`;
- `src/world_gen/land.rs`, `normal.rs` and `walkways.rs`.

## Goal
Build floors from one noise value per grid point, as `floors.md` describes ("Land, separator and
heights", "Rooms and walkways"):
- land and the biome's separator, and lakes in water biomes;
- terraced heights, on by default;
- islands joined only across their shortest gaps.

The abyss goes away.

## Today
- **Land:** `world_gen/land.rs` shapes land from three octaves of value noise (`noise.rs`) with an
  edge fade (`EDGE_FADE`, `FADE_FROM`). Below the threshold is `Terrain::Void`. Other noise
  channels carve chasms, rivers and ponds.
- **Heights** are off unless a biome sets `height_levels`. When they're on, each room gets one
  level and walkways climb between rooms on ramps.
- **Walkways** (`walkways.rs`, `search.rs`) link rooms along the cheapest set of paths plus a few
  loops, building bridges, fords, ramps and tunnels. Bridges are one point wide.
- **Presets:** `RUINS`, `CAVERNS` and `ARENA` live in `core/biomes.rs`.

## Stage A: the prototype (stops for the owner)
Build `cargo run --example terrain_noise`. It draws a floor from a seed (a top-down view is
enough) and has keys or sliders for:
- the noise kind (today's value noise, Perlin, simplex) and its scale;
- the sea level (the threshold) and the edge falloff;
- redistribution (a power curve: wide lowlands, rarer steeper hills) and the number of height
  levels;
- the separator (water, rock, void) and whether rivers stay.

It shows the land, lakes, height levels, rooms and the bridges between islands. For the bridges,
use the minimum spanning tree of the shortest gaps, plus one or two random extra bridges.

Show the owner screenshots of three or four seeds for each candidate setting. The owner picks:
- the noise and the numbers;
- whether rivers stay.

The separators are decided already: water in the Verdant Ruins and icy water in the Frost
Caverns.

**Stop until the owner has picked.**

## Stage B: the generator
- **Shape:** one value per point decides land, separator and heights, with the owner's numbers.
  - The separator is a per-biome layout rule. Use the terrain kind that fits: deep liquid for
    water and icy water (the palette makes it look icy), wall for rock, void for void. Add a kind
    only if none fits.
  - The Frost Caverns keep their caves: rooms and tunnels cut into ice and rock, on islands in
    icy water.
  - A dip inside an island is the separator too.
- **Heights** are on for every biome and terraced. Each room is flattened to one level, and
  walkways climb on ramps.
- **Bridges:**
  - Islands are joined only across their shortest gaps (the spanning tree plus one or two extra
    bridges). Walkways between islands use those bridges.
  - Keep bridges one point wide; task 42 widens them.
- **No chasms in the current biomes.** Keep the feature for later biomes.
- **Floor kinds:** cities and boss floors follow the same land rules around their templates.
  Floor 0 stays as it is; task 44 rebuilds it.
- **Checks:**
  - `validate_floor` on 1,000 seeds × every floor, for every biome;
  - the same seed gives the same floor;
  - every layout rule still visibly changes the floor (the existing test).
- **The world_gen demo** shows the new floors: heights, separators and bridges.
- **Docs:** update `floors.md` wherever the result differs from it.

## Not in this task
- The water's look (task 41).
- Cliffs, wider bridges and longer slopes (task 42).
- The clouds (task 43).
- Floor 0 (task 44).

## Done when
- The owner has picked a prototype version and seen stage B screenshots.
- Stage B floors pass validation on every seed.
- `first_floor`, `coop_first_floor` and all other tests pass.
- Clippy shows no warnings.
- `floors.md` matches the result.
