# Terrain look

How floors look: blocks, cliffs, ramps, bridges, the separators and decoration. The look never
changes what is walkable; [floors.md](floors.md) decides that.

The style is soft and friendly, with KayKit's Medieval Hexagon pack as the reference: grass with
a thin lip over each cliff edge, then earth fading into layered rock.

**Code:** `src/terrain/`, `tools/blender/terrain_blocks.py`, `assets/models/terrain_*`.

## Blocks
- Each biome has a block set modelled in Blender as unit cubes:
  - five shapes (one corner, edge, diagonal, inner corner, full);
  - ramps, liquids and bridges;
  - variants.
- For each cell and height layer, the cell's four corners pick a block and its rotation (marching
  squares). Then the block is bent into the cell's irregular shape.
- Wave function collapse picks variants and props for variety. It decides looks only.
- **Rounded corners:**
  - Each point owns the quarter of each cell around it.
  - Outer corners are a quarter circle, and inner corners have a quarter circle cut out. The
    radius is half a cell, so arcs meet the cell edges at their middles and join straight cliffs
    smoothly.
  - The blocks and the ground height characters walk on follow the same rule.
  - Cells next to bridges keep square quarters, matching the planks.

## Cliffs, ramps and bridges
- **Cliffs** are tall layered rock in the style of KayKit's Medieval Hexagon cliffs, with
  variants so long cliff lines don't repeat.
- **Ramps** are straight strips from one level to the next, with walls on their sides; they
  never form a tent. A ramp may stretch over several cells, so it climbs gently. The terrain and
  the ground height characters walk on follow the same slope.
- **Bridges** are planks two points wide.

## Separators and liquids
- **Water** looks the same wherever it is: as a separator, in lakes and in rivers.
  - Its surface has gentle low-poly waves: flat-shaded faces that rise and fall.
  - It has shoreline foam: white lines along the coast that drift outwards.
- **Other separators:** each biome gives its separator its own look (water, corrupt data, void,
  big cliffs), from its palette.
- **Shallow and deep liquid look different:**
  - A ford (shallow liquid) is light and see-through, with a sandy bed just under its surface,
    reeds and stones.
  - Deep liquid is darker and nearly opaque, lighter only along its shores.

## Decoration
- Pillars, ruins, boulders, rocks, grass, rubble, bushes and trees are KayKit models, baked into
  the block set.
- They come in greys that the game paints with the biome's palette
  ([art.md](art.md#palettes)). A tree's bark keeps its brown.
- Trees stand on wall points, so they block the way like boulders. Verdant floors have leafy
  groves; the Frost Caverns have bare trees.
