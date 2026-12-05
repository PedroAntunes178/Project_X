# Task 41: Water and shores

**Touches:**
- `src/terrain/`: the look, plus a new water material and shader;
- `src/content/biomes.rs` (palette colours) and `src/core/biomes.rs` (palette slots, if needed);
- docs: `docs/design/terrain.md` ("Separators and liquids") and `docs/design/art.md`
  ("Palettes").

**After:** 40 **Round:** 3

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/terrain.md` and `docs/design/art.md`;
- `src/terrain/look.rs`;
- `src/map/clouds.rs` with `src/map/cloud.wesl`: an existing `ExtendedMaterial` with a WESL
  shader, the pattern to follow.

## Goal
Water that looks like water: a moving surface with foam along the coasts, so the sea between
islands, the lakes and the rivers read as water rather than a flat colour.

## Today
Liquids are terrain blocks coloured from the palette (shallow and deep liquid). They are flat and
still, and nothing is drawn beyond the floor's cells. After task 40, the separator in water
biomes is deep liquid.

## What to build
- **The surface:** a water surface at sea level over the separator, lakes and rivers. It reaches
  past the edge of the floor and under the offshore cloud ring (task 43), so the water has no
  visible edge.
- **Waves:** gentle low-poly waves. Move the vertices with a few summed sine or Gerstner waves,
  and keep the faces flat-shaded.
- **Shoreline foam:** white lines along the coast that drift outwards. Bake the distance to the
  shore per vertex, or use depth fade.
- **Fords** keep their light, see-through look with a sandy bed, and deep water stays darker
  (`terrain.md`).
- **Colours** come from the biome palette, so the Frost Caverns' icy water reads cold and icy.
  Keep the look behind one biome setting, so a later separator (corrupt data, void) can swap in
  its own material.
- **Speed:** measure with four split views. Task 34 measured about 70 fps in a dev build; the
  water must not visibly lower that.
- **Docs:** update `terrain.md` and `art.md` wherever the result differs.

## Owner checkpoints
Show a short capture of the sea and a shore before polishing.

## Done when
- The sea, the lakes and the rivers have waves and foam.
- There's no visible edge to the water.
- The fps with four split views is unchanged.
- The owner has seen the capture.
- All tests pass and clippy shows no warnings.
