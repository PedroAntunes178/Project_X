# Task 24: Terrain look (height bugs, water, biome palettes)

**Touches:** `src/terrain/`, `src/art/` (materials), `src/core/biomes.rs` (a `palette` on
`BiomeDef`), `src/content/biomes.rs` (palettes), `tools/blender/terrain_blocks.py`,
`assets/models/terrain_*`, `examples/terrain_demo.rs`.
**Round:** 2, after task 22 (in parallel with 23: you own the palette part of the biome files,
23 owns `layout`). Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and the Phase 1 brief for
task 18 first.

## Goal
Make the terrain look clean and intentional: fix the height bugs from the playtest (heights stay
available even though floors are flat by default), tell shallow water from deep water, and give
every biome its own colour palette.

## Bugs from the playtest
Reports in `/Users/pantunes/Documents/Hobby/project_x/bug_reports/` (seed `1795807166516374000`):
- `19-20-51` "weird graphics" and `19-29-16`: ramps show as flat, lighter green planes that
  cut through the ground, and slopes have sharp, unmatched sides. Ramps must be real sloped
  blocks that blend into the ground on both levels.
- `19-30-18` "I see parts of the terrain I should not see": tall cliff slabs float in the void
  around the island (depth 2). Find which blocks or cliff walls are emitted for points that
  have no ground, or cliff faces that reach far past the island.
- `19-34-07`: walkable water (`ShallowLiquid`) looks the same as deep water (`Liquid`).
  Shallow water should be clearly shallow: lighter, with the ground visible under it, stones or
  reeds; deep water darker and edged.
- Test with heights switched on (a test biome or the terrain demo), since floors are flat by
  default now.

## Biome palettes
- `BiomeDef::palette`: named colours, for example ground top, ground side, cliff/rock, shallow
  and deep liquid, wood, foliage, stone props, accent (crystals, banners), fog/sky, ambient and
  sun light.
- Terrain, liquids, bridges and props take their colours from the floor's palette. Monsters,
  players and items keep their own colours.
- KayKit models (task 28, 35) colour through one small palette texture: a biome can recolour
  them by swapping or tinting that texture. Design the palette so it can drive both.
- Give the current biomes (Verdant Ruins, Frost Caverns, Tower Arena; hub and cities follow their biome)
  distinct, pleasant palettes. Use KayKit's Medieval Hexagon pack (contents images in
  `.../KayKit Medieval Hexagon Pack 1.0.1/`) as the reference for a soft, friendly look.
- The abyss and fog colour follow the palette.

## Done when
No floating slabs, no flat ramp planes, smooth slopes when heights are on, shallow and deep
water are easy to tell apart, every biome has its own palette, and the owner has seen
before/after screenshots of each biome.
