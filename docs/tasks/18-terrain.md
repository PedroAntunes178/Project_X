# Task 18: Terrain meshing (dual grid + WFC)

**Owns:** `src/terrain/`, `tools/blender/`, `assets/models/terrain_*`, `examples/terrain_demo.rs`.
**Round:** 2 (in parallel with task 2: build against `FloorGrid::lattice` test floors).
Read `CLAUDE.md` and `docs/design/game-design.md` ("Floor shape and look") first. Study
`examples/terrain_prototype.rs` and `tools/blender/terrain_blocks.py`: they already do the core
of this task.

## Goal
Turn the `FloorGrid` resource into the 3D floating island, from each biome's Blender block set.

## Requirements
- **Block sets:** load `BiomeDef::block_set` (a glb with `block_1`, `block_3`, `block_5`,
  `block_7`, `block_15`, plus optional variants like `block_3_v2`) and copy the meshes out once
  loaded (see the prototype's `load_blocks`).
- **Dual grid:** for every quad in `FloorGrid::quads` and every height layer, build the 4-bit
  corner mask (corner solid = ground at or above this layer), pick block + rotation, bend it into
  the quad with bilinear mapping, and merge everything into a few chunk meshes (e.g. per 8×8 area)
  so fog of war (task 15) can hide parts. The bottom layer's cliffs reach into the abyss.
- **Terrain kinds:** points with `Void` are empty; `Ramp` points get ramp/stair blocks; liquids
  (`ShallowLiquid`, `Liquid`) get a liquid surface whose look comes from the biome (water,
  magma, corrupted data…); `Bridge` points get a bridge over the liquid or chasm below; `Wall`
  points get a pillar/ruin prop. Extend the block set and `tools/blender/terrain_blocks.py` as
  needed (ramp, liquid, bridge, wall blocks).
- **Wave function collapse for variety:** where several block variants or props fit, choose them
  with a small WFC solver (rules such as "waterfall only below a cliff edge", "ruins cluster",
  "no two identical variants side by side"). Use `RunRng::for_floor(depth, "terrain")`. WFC only
  affects *looks*, never walkability (the layout comes from task 2).
- **Biome look:** per-biome tint/material, ambient light, fog colour and a few light sources
  (crystals, torches); the abyss fades into fog.
- Rebuild on `FloorGenerated`; despawn with the floor.
- **Demo:** a lattice floor with hand-set heights and terrain, `R` to re-roll variants.

## Ground height
- The terrain surface must match `FloorGrid::ground_height`: bilinear across a quad on ramps,
  a step at the quad's middle at cliffs. IK feet, loot and projectiles use that function, so if
  the blocks put cliff edges elsewhere, feet will float or sink. Add a test or a debug overlay
  that compares the two.

## Per-biome terrain style
- `BiomeDef::terrain_style` names a rule set in this module (`"ruins"`, `"ice_caves"`,
  `"arena"`): which block variants and props to use and the WFC rules (e.g. ruins cluster and
  overgrow, ice caves get icicles and frozen pools, the arena stays clean). Use
  `layout.props` as the prop density. Unknown styles fall back to a plain rule set with a
  warning.

## Done when
Any `FloorGrid` renders as a seamless island with cliffs, ramps, liquids, bridges and props; variants differ
by seed; the demo runs at a smooth frame rate on a 96×96 floor.
