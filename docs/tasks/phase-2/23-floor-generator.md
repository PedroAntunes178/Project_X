# Task 23: Floor generator v2 (noise islands, rooms, walkways)

**Touches:** `src/world_gen/`, `src/content/biomes.rs` (the `layout` part), `src/core/biomes.rs`
(`LayoutRules` fields), `examples/world_gen_demo.rs`, `docs/design/game-design.md` ("Floor shape
and look", "Exploration").
**Round:** 2, after task 22. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md`, the Phase 1 brief
for task 2 and task 22's report first.

## Goal
Floors that read like places: islands of land shaped by noise, rooms placed on them, and paths
between the rooms found by pathfinding, instead of zones split by barriers. Floors are **flat**
by default; height levels stay available per biome.

## The idea (from the owner)
1. **Land from noise:** sample smooth noise (Perlin or similar) at every grid point; points above
   a threshold are ground, the rest is `Void`. This gives one or more natural-looking islands.
2. **Rooms:** place rooms at random (sizes and counts from the biome's `LayoutRules`), not
   overlapping, preferring land. A room is a set of points with a role: start, stairs, treasure,
   locked room, secret room, monster lair, station.
3. **Walkways:** connect the rooms with paths found by A\* on the point graph, along a spanning
   tree plus a few extra loops. The path cost decides what gets built: cheap over ground, more
   expensive over `Void` (where the path becomes a `Bridge` walkway) and over water (a ford or a
   bridge), so paths prefer land but can jump between islands.
4. Wave function collapse stays for *looks* (task 18's terrain variety); it may be used for
   something else later.

Work out the details and show the owner world_gen demo screenshots of a few seeds before
polishing.

## Requirements
- Generators work **directly on the `FloorGrid` graph** (neighbours, flood fill, A\*, distances
  between point positions), not on a lattice canvas. Remove the canvas sampling step task 22 added
  when nothing needs it any more.
- **Per-biome rules** (`LayoutRules`): noise scale and land threshold, room count and size range,
  extra loops, liquid amount (ponds and rivers as noise bands, crossed by walkways), wall and
  ruin density, chasms, `height_levels` (0 = flat, the default for every biome now), secret and
  locked room chances. Every parameter must visibly change the result. Keep the `"ruins"`,
  `"caverns"` and `"arena"` styles as presets of these rules.
- **Heights (optional):** when a biome has height levels, rooms get a level each, and walkways
  between levels get `Ramp` points. Test both flat and terraced floors.
- **Secrets and keys:** a locked room's only walkway ends in a `LockedDoor`; a secret room's only
  way in is a `SecretWall`. Doors and secret walls sit *in* the walkway where it enters the room,
  with walls or void on both sides, never at a cliff edge (bug `19-41-03`).
- **No visible but unreachable land** (bug `19-28-08`): every ground point is reachable (except
  secret and locked rooms, until opened), or deliberately decorative and clearly separate (a far
  floating rock without items).
- **Spawns** as today (player start, stairs far from it, monsters per room from habitats,
  gatherables, chests, keys, stations, the mini-boss in a room away from the start), now chosen
  per room. Keep task 21's rule: a floor with a Gold-Key chest always holds a reachable Gold
  Key.
- **Hub, cities, boss floors:** keep their rules (hand-made hub, calm city with NPC spots, the
  boss arena stamped and reached through a procedural approach). Leave room for task 30 to put
  buildings on city and hub floors (reserved footprints).
- `validate_floor` on 1,000 seeds × all floors, for every biome; same seed → same floor; two
  biomes from one seed look different.
- **Demo:** the world_gen demo shows rooms, walkways and their roles; keys to re-roll and to
  toggle heights.

## Done when
Floors are made of rooms and walkways on noise-shaped islands, flat by default, pass validation
on every seed, and the owner has seen and approved demo screenshots.
