# Task 25: Fog of war as clouds

**Touches:** `src/map/fog.rs` (and `src/map/mod.rs` scheduling), cloud models in
`assets/models/kaykit/` (copied), `content/` model registration for them,
`examples/map_demo.rs`.
**Round:** 3, after task 22. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md`, the Phase 1 brief
for task 15 and `src/map/fog.rs` first.

## Goal
Unexplored parts of a floor are covered by soft, drifting clouds instead of black blocks (see the
black shapes in most playtest screenshots, e.g. `bug_reports/2026-11-27_19-26-57/`). Exploring
parts the clouds, as if walking out of a mist.

## Requirements
- **Same rules as today:** what is hidden doesn't change (unexplored points, secret rooms until
  found, monsters out of sight). Only the look changes. Secret rooms must stay fully hidden:
  no gaps between clouds that show what's under them.
- **Clouds:** low-poly puffs over every fogged area, slightly above the ground and props, in
  layers of different sizes so the cover looks like one cloud bank, not a grid of balls.
  KayKit's `cloud_big` / `cloud_small` (Medieval Hexagon pack, `Assets/gltf/decoration/nature/`)
  are a good start; copy them, don't edit the originals.
- **Misty edges (owner, 28 Nov 2026):** the fog should look like mist clouds, a bit
  transparent near its edges (where it meets explored ground), so the terrain is just a little
  visible there. Deeper inside the fogged area it stays opaque: secret rooms and anything a
  few points away from explored ground must stay fully hidden.
- **Motion:** clouds drift and bob a little (cosmetic randomness, never `RunRng`); when a point
  gets explored, the clouds over it shrink, fade or roll away over about half a second
  (`core::motion::SecondOrder`), not pop.
- **Colour:** clouds take the biome palette's fog colour once task 24's palette exists
  (white-grey until then).
- **Edges of the island:** the abyss keeps its own dark fog; clouds only cover land that is not
  yet explored, so the island's outline still reads.
- **Performance:** a floor can have thousands of fogged points. Share one mesh and material
  (instancing), place clouds per small area rather than per point, and update only the areas that
  changed. Measure: no frame drop when a big area is revealed at once (the Cartographer's
  Scroll).
- **Seen vs. in sight:** explored areas out of sight could get a light haze; try it and show the
  owner (optional).

## Done when
Every floor starts under clouds that part smoothly as you explore, the Cartographer's Scroll
clears them without a hitch, secret rooms stay hidden, and the owner has seen a short capture or
screenshots.
