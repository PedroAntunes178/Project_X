# Task 34: Co-op camera (shared, split when apart)

**Touches:** `src/camera/`, `src/ui/` (HUD and window layout per viewport), `src/map/view.rs`
(mini-maps per viewport), `examples/camera_demo.rs` or the player demo,
`docs/design/game-design.md` (co-op section).
**Round:** 5, after task 33. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and task 33's
report first.

## Goal
One isometric camera frames all players while they're close; when they move far apart, the
screen splits so each player keeps a good view, and it merges again when they come back
together (like the LEGO games' dynamic split-screen).

## Requirements
- **Shared view:** the camera follows the players' centre and zooms out a little to keep
  everyone on screen, up to a limit.
- **Splitting:** past that limit, split into one viewport per player. With two players, the
  split line is perpendicular to the line between them (a rotating diagonal split), so each
  player sees in the direction of the other; with three or four, propose a layout (fixed
  quarters is fine). Merging back happens when they're close again, with hysteresis so it
  doesn't flicker.
- **Smooth transitions:** cameras move with `core::motion::SecondOrder`; the split line fades
  or slides in, never pops. Teleports (`Teleported`, floor changes) snap the camera.
- **Implementation hint:** Bevy supports several cameras with viewports; a rotating diagonal
  split needs each camera rendered to a texture and a mask or a custom pass combining them.
  Start with a vertical split if the diagonal is too much work, and tell the owner.
- **UI per viewport:** each player's HUD, mini-map and windows stay inside their viewport while
  split and move to their corners when merged.
- **Fog of war, clouds, picking:** clicking and selection use the right camera for the mouse
  player; fog and clouds look right in every viewport.
- **Performance:** two viewports at a smooth frame rate on the owner's Mac (M3 Pro).

## Done when
Two players walking apart see the screen split smoothly and merge when they meet again, the UI
follows the viewports, and the owner has tried it with a controller and the keyboard.
