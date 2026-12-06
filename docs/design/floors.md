# Floors

How a floor is shaped: the grid, the land and what separates it, heights, rooms, walkways and
buildings. A seeded generator decides the layout (terrain, heights and spawns), and every floor
must pass the fairness check. Blocks and wave function collapse only decide how a floor looks
([terrain.md](terrain.md)). The same seed always gives the same floor, and nothing a player does
changes it.

**Code:** `src/world_gen/`, `src/core/grid.rs`, `src/core/biomes.rs` (layout rules),
`src/content/biomes.rs`, `src/content/structures.rs`, `assets/arenas/`.

## The grid
- **Irregular grid** (a "dual grid", Townscaper's hex-derived quads). The generator starts from a
  big hexagon of triangles, merges random pairs into quads, subdivides every shape into small
  quads and then relaxes them.
  - Cells are irregular four-sided shapes about 2 m across, and 3 to 6 of them meet at a point.
  - No cell is square, and the floor never looks like a warped chessboard.
  - The hexagon is only the canvas: the generator shapes the land inside it.
- **Points carry the gameplay** (height level, terrain). The cells between them carry the looks.
- Generators and gameplay work directly on the point graph: neighbours, flood fill, pathfinding,
  distances between point positions, the nearest point.

## Terrain kinds
| Kind | Movement | Sight |
|---|---|---|
| ground, ramp, bridge, open door, stairs | walkable | open |
| shallow liquid (a ford) | walkable, slow | open |
| deep liquid, void | blocked | open |
| wall (ruins, pillars, rock, boulders, trees), building wall | blocked | blocked |
| furniture | blocked | open |
| secret wall, locked door | blocked until found or opened | blocked |

Liquids look different in each biome but behave the same: they are barriers and do no damage.

## Land, separator and heights
One smooth noise value per point (fractal simplex noise sampled at the point's position) shapes
the whole floor:
- **Land and separator:** above the biome's threshold (its sea level) is land. Below it is the
  biome's **separator**, whatever lies between islands.
  - Each biome has its own separator: water in the Verdant Ruins, icy water in the Frost Caverns.
    Other biomes may use corrupt data, void or big cliffs.
  - Islands too small to matter (under 20 points) sink into the separator.
- **Lakes:** a dip below the threshold inside an island is the separator too. It makes a lake
  only in a biome whose separator is water.
- **Edges:** the value fades towards the edge of the floor, so every floor ends in its separator.
- **Heights:** the same value sets the land's height, on every biome.
  - It is reshaped first, so lowlands are wide and flat and hills are rarer and steeper.
  - Then it is cut into levels, up to the biome's highest level. One level is a 1.6 m cliff.
  - Crumbs of a level (patches under 12 points) take the level around them, except on the
    shore, so coasts stay low.
- **Rivers:** a biome can add bands of liquid across the land, crossed by fords and bridges, but
  no current biome has them.
- **Chasms** (holes of void in the land) are possible, but no current biome has them.

Walking between levels needs a ramp; anywhere else, a level change is a cliff that blocks
movement. Higher ground blocks line of sight, and standing on it lets you see over lower ground.

## Rooms and walkways
A floor reads like a place, not a field split by barriers.
1. **Rooms** are placed on the land, never overlapping, each on flat ground at one level. Each
   room has a role:
   - start;
   - stairs (the room farthest from the start);
   - treasure (a dead end with chests);
   - locked room and secret room;
   - monster lair (more monsters, and the mini-boss);
   - station room (field stations, a campfire);
   - plain rooms.

   Ruined rooms have broken walls around them.
2. **Islands** are joined only across their shortest gaps, before any walkway is laid:
   - The fewest and shortest crossings link every island (a minimum spanning tree of the gaps).
   - Extra crossings are added so the floor isn't one long chain: one or two on the first
     floor's size, proportionally more on bigger floors.
   - The same two islands may be joined more than once, by crossings well apart (16 m or more)
     and not much longer than their shortest gap (6 m at most).
   - A crossing is a **bridge** over the separator, at the level of its lower bank, or a
     **ford** where the separator is shallow liquid: liquid whose value is only a little below
     the sea level. Where both fit, the ford wins unless the bridge is more than 6 m shorter.
   - A ford is a sandbank: its path plus the shallows around it. Islands that sank for being
     too small come back where a ford reaches them, as stepping stones.
3. **Walkways** connect the rooms. Pathfinding on the point graph finds the cheapest set of paths
   that reaches every room, plus a few extra loops. Between islands they cross only on the
   bridges and fords. What else a path crosses decides what is built:
   - nothing on land;
   - a ramp up a level;
   - a ford or a bridge over a river;
   - a tunnel through rock.

   Bridges are two points wide, and slopes may stretch over several cells.
4. **Locked and secret rooms** have exactly one walkway.
   - Its door (a locked door or a secret wall) sits in the room's wall where the walkway comes in.
   - It has wall on both sides and flat ground in front.
   - Other walkways never cross these rooms.
5. **Nothing is out of reach:** anything walkable that still can't be reached is connected or
   removed. There is no land you can see but never reach, unless it's clearly decorative.

## Biomes
Each biome has its own generation rules: one generator, different numbers. Every number visibly
changes the floor, and hazards (obstacles, chasms) grow with depth. The rules cover:
- the separator, the noise scale and the land threshold;
- height levels and how steep the hills are;
- room count and size, extra loops and walkway width;
- rivers, chasms, room walls, obstacles and rock;
- secret and locked room chances;
- prop density.

The biomes:
- **Verdant Ruins:** grassy islands in a sea, with lakes and ruined rooms, three levels above
  the lowest.
- **Frost Caverns:** icy islands in icy water, with caves and tunnels cut into ice and rock, and
  icy lakes. Two levels above the lowest, with rarer, steeper hills than the Ruins.
- **Tower Arena:** one big room ringed by its separator.

## Hand-made floors
City templates and boss arenas are text templates painted onto the grid:
- Each grid point takes the template cell under it.
- Ramps and bridges that fall between points are repaired by the same connecting step as
  walkways.
- Cities mark **building footprints** where buildings stand.
- A city stands in its biome's separator.
- A boss floor stamps the arena at the far end, as an island of its own, and builds the approach
  (islands, rooms, crossings, walkways) leading to its entrances. Crossings reach the arena only
  at its entrances.

The tutorial island is generated, not hand-made ([tutorial.md](tutorial.md)).

## Buildings you can walk into
- **Modules:** buildings are small rectangles of 2 m modules (walls, windows, one doorway,
  furniture), built from text layouts in the content.
- **Kept or abandoned:** kept buildings stand only in safe zones, meaning the tutorial island and
  cities. Everywhere else, buildings are **abandoned ruins**:
  - cracked walls, scaffolding, some walls fallen into walkable rubble, a dirt floor;
  - 1–2 per normal or boss floor, in ordinary rooms;
  - sometimes with monsters or a chest inside.
- **No roofs:** while a player is inside, the walls facing the camera sink to a low stub. They
  rise again when everyone has left.
- **Furniture:** big pieces (beds, tables, shelves, the bar) block the grid points around them,
  so you walk around them. Candles and chairs don't. The doorway and any NPC's spot stay free,
  and no room is ever cut in two.
- **The grid is fitted to the walls:** the grid points nearest each wall line move onto it (a
  meter at most, and cells stay convex). So the wall points make the walls exactly, and walking,
  sight, the map and the fog follow them.
- Who lives in which city building is in [npcs.md](npcs.md).

## Fairness
- A key is always reachable without passing through its own door.
- The stairs are always reachable without secrets or keys.
- A floor with a Gold-Key chest always holds a Gold Key, lying in the open part of the floor.
- **Seed check:** when a run starts, the tower plan and every floor are generated and checked up
  front. Bad random seeds are logged and skipped. A seed given with `SEED=` only warns.
