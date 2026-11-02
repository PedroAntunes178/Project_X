# Task 11: Persistence (profiles, saves, leaderboard, settings)

**Owns:** `src/persistence/`, `examples/persistence_demo.rs`.
**Round:** 1. Read `CLAUDE.md`, `docs/design/game-design.md` ("Saves, menus, leaderboard")
and `docs/design/past-life.md` first.

## Goal
Everything that survives closing the game, stored as `.ron` files (serde + ron).

## Requirements
- Save directory per OS (e.g. `~/Library/Application Support/project_x/` on macOS; a
  `saves/` folder next to the game is fine to start). Use `serde` + `ron`, pretty-printed.
- **Profiles:** 3 slots. A `Profiles` resource + API (functions/messages) for the UI: list,
  create, delete, select. Each profile: name, stats (runs, best depth), `Settings`, past life,
  and an optional run in progress.
- **Run save on floor entry** (`FloorGenerated`): `RunState` + the player's components that
  matter (`Health`, `Skills`, `Inventory`, `Equipment`, `Gold`, `StatusEffects`). **Continue**
  restores them and sends `TravelRequested { depth }`.
- **On `RunEnded`:** delete the run in progress, add a leaderboard entry (depth, time, seed,
  character, weapon, cause, victory), and save the `PastLife` record (see `past-life.md`).
- **Leaderboard:** local, all profiles; sorted victories first, then depth (desc), then time (asc).
- Version field in every file; unknown/old files are reported, not crashed on.
- Unit tests: round-trips for every file type, leaderboard sorting.

## Stats and abilities
- Save `Stats` with the player components; `RunState` already includes `known_abilities`.
- The `PastLife` record includes stat XP too (see `past-life.md`).

## Done when
Profiles, run saves, leaderboard, settings and past life persist across restarts (demo shows it).
