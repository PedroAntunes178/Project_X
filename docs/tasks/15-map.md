# Task 15: Map, mini-map & fog of war

**Owns:** `src/map/`, `examples/map_demo.rs`.
**Round:** 3. Read `CLAUDE.md` and `docs/design/game-design.md` ("Exploration") first.

## Goal
Players reveal floors as they explore; the map remembers; secrets stay hidden until found.

## Requirements
- Each frame (or on movement), mark floor points in line of sight (`FloorGrid::line_of_sight`, a sight
  radius) as explored in `RunState::floor_memory[depth]` (`mark_explored`). With several
  players, everyone's sight counts (shared map).
- **Mini-map** (corner) and **full map** (Space toggles, Esc closes): drawn from a small `Image`
  texture: draw each explored quad of `FloorGrid::quads` as a small polygon (the grid is irregular),
  updated as points are explored. Icons for seen stairs, chests,
  NPCs, locked doors, players.
- **Fog of war in 3D:** hide or darken terrain chunks and entities that are unexplored or out of sight
  (e.g. toggle `Visibility` of terrain chunks from task 18 and monster entities), so secret rooms can't be seen over walls.
- `Effect::RevealFloor` (Cartographer's Scroll): marks every point explored and shows secret walls
  on the map (expose a message/function for the effects task).
- Clicking a suspicious `SecretWall` opens it (`FloorMemory::opened_points`, turn the point into
  `Terrain::Ground` in the `FloorGrid`).
- **Demo:** a generated or hand-made floor with a secret room.

## Windows
- The full map gets `ModalWindow`; the mini-map doesn't.

## Round 2 is merged
- The Cartographer's Scroll sends `core::messages::RevealFloorRequested`; handle it here.
- Terrain chunks carry `core::components::TerrainChunk` (with the points each one draws) and
  `TerrainPart`: hide chunks with `Visibility::Hidden` for fog of war.

## Done when
Exploring reveals the map, revisiting a floor shows the remembered map, secrets stay invisible
until found or revealed.
