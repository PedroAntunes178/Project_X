# Audio

Sound follows what happens in the game: every sound answers something gameplay already does.

**Code:** `src/audio/`, `src/content/sounds.rs`, `assets/audio/` (licenses in
`assets/audio/LICENSES.md`).

## What plays
- **Music:**
  - a looping theme for each biome, plus themes for the tutorial island, cities and bosses;
  - calm and combat layers that blend as fights start and end;
  - crossfades when the floor changes, and ducks while paused.
- **Ambience:** a background loop per biome (wind, drips, birds), plus sounds placed in the world
  (waterfalls, campfire crackle, cauldron bubbling).
- **Effects:**
  - footsteps that match the ground and the walk, with splashes in water;
  - swings, hits and spells;
  - potions shattering, pickups and level-ups;
  - UI clicks.

## How sounds are defined
- **Definitions:** sounds are definitions, each with:
  - files picked at random for variety;
  - volume and pitch variation;
  - 2D or 3D, looping, and a category.
- **Who names them:** biomes name their music and ambience, and monsters their attack, hurt and
  death sounds.
- **Swapping files:** changing a sound or a piece of music never needs code changes.
- **Volume sliders:** master, music, ambience, effects and UI.
