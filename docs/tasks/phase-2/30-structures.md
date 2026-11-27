# Task 30: Structures (buildings you can walk into)

**Touches:** `src/world_gen/` (footprints and placement), `src/core/grid.rs` (only if a
footprint needs a new `Terrain` or spawn kind), a new `src/content/structures.rs` (and the
definition type in `core` if needed), a small `structures` visual part in `src/art/` or
`src/terrain/` (walls fading when a player is inside), `assets/models/kaykit/` (copied pieces),
`assets/models/LICENSES.md`, `src/npcs/spawn.rs` (NPCs at their buildings),
`examples/world_gen_demo.rs`.
**Round:** 4, after task 23. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and task 23's
report first.

## Goal
Put buildings on the floors that players can **walk into**. Kept, lived-in buildings exist only
in the **safe zones** (hub and cities). Everywhere else, structures are **abandoned**: monsters
don't keep houses up, so they are ruins with broken walls, rubble and cobwebs.

## Decided
- Players can go inside buildings, unless that turns out too complicated; if so, stop and tell
  the owner what makes it hard before falling back to decoration only.
- Nice buildings only on hub and city floors; normal and boss floors only get abandoned ones.

## Suggested approach (check it, propose changes)
- **Enterable buildings from modular pieces:** KayKit's **Dungeon Pack** has wall pieces in many
  states (`wall`, `wall_doorway`, `wall_window_open/closed`, `wall_arched`, `wall_corner`,
  `wall_half`, `wall_broken`, `wall_cracked`, `wall_*_scaffold`), floors (`floor_tile_*`,
  `floor_wood_*`, `floor_dirt_*`), `pillar`, `stairs`, shelves, tables, beds, barrels, crates,
  candles and torches. The **Restaurant Bits** pack has walls, doors and windows with curtains
  (a tavern), and **Furniture Bits** has beds, tables, chairs, shelves and rugs. A building is a
  small rectangle of floor tiles with walls on its edges and a doorway.
- **No roofs, or roofs that hide:** in an isometric view, the walls and roof between the camera
  and a player inside must get out of the way: lower, fade or hide the camera-facing walls (and
  the roof, if there is one) while any player is inside, and bring them back when they leave.
- **Kept versions** (hub, cities): whole walls, windows, doors, furniture, lights, the biome
  palette where it fits. **Abandoned versions** (other floors): the same layouts built from
  `wall_broken`, `wall_cracked`, scaffolding, `rubble_*`, cobwebs (Mixed Bag 2), fallen
  furniture, overgrowth; sometimes a chest or monsters inside.
- **Outside-only landmarks:** KayKit's Medieval Hexagon buildings (homes, tavern, market,
  blacksmith, church, windmill, well, watchtowers, `building_destroyed`) are whole closed models
  that sit on hex tiles. Use them as non-enterable landmarks and backdrops (cut off the hex base
  in a copy), e.g. a windmill or church in a city.
- **Other ruins:** the Halloween pack's `crypt`, `shrine`, graves, broken fences and dead trees
  for dark biomes; the Medieval Hexagon pack's walls and towers for fortified ruins.

## The grid problem
Modular walls are straight, and the floor grid (task 22) is irregular. A building needs a small
regular patch: either stamp a regular patch of points into the grid where the building goes (as
boss arenas are stamped), or fit wall pieces to the quads' edges. Work out which, show the owner,
and make sure walking, line of sight and the fog of war follow the walls exactly (the wall
points block, the doorway and the inside are walkable).

## Requirements
- A **structure definition** (content): its layout (floor tiles, walls, doorway, furniture
  spots), kept or abandoned look, which floors it can appear on (hub, city, biomes, depth
  range), and its role in safe zones (tavern, shop, healer's house, rune teacher's study) that
  ties NPCs to buildings.
- **Placement:** world_gen places structures on flat walkable ground (task 23 reserves room on
  hub and city floors), keeps the doorway connected to the rest of the floor, and never breaks
  `validate_floor`. Placement uses the floor's `RunRng` stream; looks may use cosmetic
  randomness.
- **Safe zones:** NPCs stand inside or at the door of their building (merchant at the market,
  tavern keeper behind the bar, healer, rune teacher with the rune desk inside).
- **Abandoned structures** on normal floors as rooms or room decoration (task 23's rooms can be
  a ruined building), by biome.
- The fog of war hides buildings and their insides like other props; a building's inside is
  only seen from inside or through its doorway and windows if that's easy.
- **Demo:** the world_gen demo shows footprints; the game shows a city and a ruin.

## Done when
The hub and cities have buildings players can walk into with their NPCs inside, normal floors
have abandoned ones, walls get out of the way when a player is inside, every floor still passes
validation, and the owner has seen screenshots of both kinds.
