# Task 42: Cliffs, bridges, slopes and scenery

**Touches:**
- `tools/blender/terrain_blocks.py` and `assets/models/terrain_*` (block sets);
- `src/terrain/` (blocks, style, variety, mesher);
- `src/content/gatherables.rs` (where the ore node and tree models are registered today);
- `src/world_gen/walkways.rs` (bridge width, slopes);
- `src/core/grid.rs` (the ramp and slope rules, ground height);
- KayKit copies in `assets/models/kaykit/` and `assets/models/LICENSES.md`;
- docs: `docs/design/terrain.md` ("Cliffs, ramps and bridges"), and `docs/design/floors.md`
  ("Rooms and walkways"), if the bridge or slope rules change.

**After:** 40 **Round:** 3, next to task 41. Both change `src/terrain/` but not the same files;
say so if that changes.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/terrain.md` and `docs/design/floors.md`;
- `tools/blender/terrain_blocks.py`;
- in `src/core/grid.rs`, the ramp rules: `ramp_partner`, `is_slope_quad` and `ground_height`.

## Goal
Terrain that looks good now that heights are back: tall layered cliffs like KayKit's Medieval
Hexagon pack, bridges two points wide, and slopes that can stretch over several cells. These are
the "pieces bigger than one square" from the owner's notes.

## Today
- Each cell bends one Blender block (marching squares).
- A ramp slopes only through the two cells on either side of the edge it climbs.
- Bridges are one point wide.
- The cliffs are the block set's simple earth-and-rock sides.

## What to build
- **Cliffs:**
  - layered rock with a grass lip, in the style of KayKit's Medieval Hexagon cliffs, with
    variants so long cliffs don't repeat;
  - built in `terrain_blocks.py` from copied KayKit pieces where they fit;
  - every biome's palette still paints them.
- **Bridges two points wide:** walkways lay them, and their planks look right where they meet the
  land.
- **Longer slopes:** a ramp may stretch over several cells, so it climbs gently.
  - The terrain and `ground_height` must keep following one shared rule.
  - Walking and line of sight must stay correct on the new slopes. Add tests for them.
- **Scenery:**
  - Place task 38's ore node and tree on floors as decoration (`art.md`, "World objects, items
    and props"). They are props the terrain picks, like boulders, and they can't be gathered.
  - Their models are registered in `src/content/gatherables.rs`. Move them next to the other
    decoration if that reads better, and update the comment that says they wait to become
    gatherables.
- **Whole models across cells (try it):** straighten the grid points under a bridge, the way task
  30 fits the grid to building walls, so a whole KayKit bridge model fits on them. Keep it if it
  looks better than the bent planks; otherwise say why in the report.
- **Docs:** update `terrain.md` (and `floors.md`) wherever the result differs.

## Owner checkpoints
Show screenshots of cliffs, a wide bridge and a long slope on two biomes before polishing.

## Done when
- The new cliffs, bridges and slopes are in, and walking and sight are tested on them.
- Every floor still passes validation.
- The owner has approved the screenshots.
- All tests pass and clippy shows no warnings.
