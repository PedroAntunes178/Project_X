# Task 1: Isometric camera + player controller

Owns: `src/camera/`, `src/player/`, `examples/player_demo.rs`.
Read `CLAUDE.md` first.

## Goal
A capsule player you can move around a flat plane, seen from a fixed isometric camera that follows it.

## Requirements
- `PlayerPlugin`: on `OnEnter(AppState::InRun)` spawn the player (capsule mesh, `Player`, `Faction::Player`,
  `Health`, `Level(1)`, `Skills::default()`, `Inventory::default()`, `DespawnOnExit(AppState::InRun)`).
- Input system: WASD (camera-relative, so "up" goes up the screen) writes `MoveIntent`.
  Left mouse writes `AttackIntent` aimed at the cursor's point on the ground plane. `E` writes `InteractIntent`.
- Movement system: reads `MoveIntent` (not the keyboard) and moves the entity with a speed constant.
  Keep `GridPos` in sync with the world position. Face the movement direction.
- `CameraPlugin`: `Camera3d` at a fixed isometric angle (e.g. 45° yaw, ~35-50° pitch), smoothly following
  the player; a directional light. Mouse wheel zoom within limits is a nice bonus.
- Demo: ground plane + a few cubes for reference, starting in `InRun`.

## Done when
Moving, aiming and interact presses log/produce the right messages; the camera follows smoothly.
