# Exploration

What the players learn about a floor as they explore it: the map, the fog of war and its secret
rooms.

**Code:** `src/map/`, `src/core/memory.rs` (floor memory), `src/terrain/` (what the fog hides).

## Map
- **Two maps:** a mini-map and a full map (M), drawn from the points explored on the floor.
  Points are revealed by line of sight.
- **Icons:** the stairs, chests, NPCs and doors get icons once seen.
- **Co-op:** how the mini-map works with several players is in [coop.md](coop.md#hud).

## Fog of war
- **The clouds:** unexplored ground lies under a bank of soft, drifting low-poly clouds in the
  biome's cloud colour. At the fog's edge they thin into see-through mist.
- **Clearing:** when ground is explored, its clouds shrink and thin away over about half a
  second, so nothing pops.
- **Everything is drawn under the clouds,** so gaps between them give glimpses of what lies
  beneath.
- **Still hidden until explored:**
  - monsters, chests, loot and remains under the clouds;
  - the inside of a secret room, until the room is found.
- **Only where a camera looks:** clouds stand only in camera views (every split view counts).
  Their sizes are random and don't grow deeper into the unknown.
- **The offshore ring:** a ring of clouds stands a little offshore, framing the floor and hiding
  its edge, also once everything is explored.
- **Clicks** pass through the clouds.

## Floor memory
Each floor remembers its explored points, opened chests and doors, found secrets and gathered
plants, and saves them with the run.

## Secret rooms
A secret room hides behind a wall with a subtle hint. The wall is found by clicking it, or with
the Cartographer's Scroll ([items.md](items.md#special-items)). Where secret rooms go is in
[floors.md](floors.md#rooms-and-walkways).
