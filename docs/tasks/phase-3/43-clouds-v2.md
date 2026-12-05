# Task 43: Clouds v2

**Touches:**
- `src/map/` (`clouds.rs`, `fog.rs`, `cloud.wesl`);
- `src/terrain/`: what the fog hides, including the building pieces in `structures.rs`;
- `src/camera/api.rs`, only to read where each camera looks;
- `examples/map_demo.rs`;
- docs: `docs/design/exploration.md` ("Fog of war").

**After:** 40, 41 (the offshore ring stands over the water). **Round:** 3, after task 41.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/exploration.md`;
- the headers of `src/map/clouds.rs` and `src/map/fog.rs`;
- `src/terrain/structures.rs` (`show_explored_pieces`).

## Goal
The fog that `exploration.md` describes:
- everything is drawn under the clouds, and glimpses through gaps are welcome;
- clouds stand only where a camera looks, with random sizes;
- a ring of clouds stands a little offshore and frames the floor.

The half-built buildings go away.

## Today
- **Puffs:** one puff every 2.6 m over all the land, made once per floor and drifted every frame.
  Puffs grow deeper into the unknown so the bank has no gaps.
- **Hidden terrain:** the fog hides whole terrain chunks with no explored point.
- **Buildings:** a building's pieces appear one by one as the ground around them is explored;
  that is the half-built look.
- **Hidden contents:** monsters, chests and remains in unexplored ground aren't drawn.

## What to build
- **Draw everything:** all terrain and every building piece, from the start.
- **Keep hidden** what `exploration.md` lists as hidden: monsters, chests, loot and remains under
  the clouds, and the inside of a secret room until it is found. For secret rooms, keep the clouds
  over them solid, or hide what's inside; whichever is simpler.
- **Puffs only where a camera looks:**
  - Take the ground area each camera sees, and use the union of every split view.
  - Take the puffs from a reused pool, not spawned and despawned every frame.
  - Each cell's puff keeps the same look when it comes back into view: a hash of the cell, never
    `RunRng`.
- **Random sizes** that don't grow deeper into the unknown. Small gaps are fine.
- **The offshore ring:** a ring of clouds a little offshore, over the separator. It stays when
  everything is explored, and it hides the edge of the floor.
- **Keep what works:** the mist at the fog's edge, the gradual clearing, clicks passing through,
  and the palette colour.
- **Speed:** measure fps with one and with four split views, before and after.
- **Docs:** update `exploration.md` wherever the result differs.

## Owner checkpoints
A short capture: walking out of the fog, a building at the edge of the fog, and the offshore
ring.

## Done when
- The fog looks like `exploration.md` describes, with no half-built buildings.
- Secret rooms stay hidden until found.
- The fps is no worse than before.
- The owner has seen the capture.
- `map_demo` runs, all tests pass, and clippy shows no warnings.
