# Task 12: Bug report (F9)

**Owns:** `src/bug_report/`, `examples/bug_report_demo.rs`.
**Round:** 1. Read `CLAUDE.md` and `docs/design/game-design.md` ("Dev tools") first.

## Goal
Press F9 anywhere, type what went wrong, and get a folder an AI agent can work from.

## Requirements
- F9 (`Settings::keys.bug_report`): take a screenshot first (Bevy `Screenshot::primary_window()`
  + `save_to_disk`), then open a small text box with `ModalWindow` (freezes single-player) (Bevy UI text input,
  see `bevy_ui_widgets`). Enter saves, Esc cancels.
- Saves `bug_reports/<timestamp>/`:
  - `screenshot.png`;
  - `state.ron`: `AppState`, `RunState` (seed, depth, plan...), and every component of player
    entities, using reflection (`Reflect` is derived on core types), plus the current `FloorGrid`
    dimensions;
  - `report.md`: the message, game version, seed, depth, floor kind and biome, how to reproduce
    (`SEED=<seed> cargo run`), the last ~200 log lines (capture logs via a custom log layer, see
    Bevy's `examples/app/log_layers_ecs.rs`), and a pointer to `state.ron`.
- Works in every state (menus included) and must never crash the game.

## Done when
F9 in the menu and in a run produces a complete folder; `report.md` is readable on its own.
