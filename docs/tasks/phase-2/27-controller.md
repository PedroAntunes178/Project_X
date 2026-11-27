# Task 27: Controller support

**Touches:** `src/player/` (input), `src/camera/`, `src/ui/` (navigation and button prompts),
`src/core/settings.rs` (gamepad bindings), `src/core/input.rs`, `examples/player_demo.rs`,
`docs/design/game-design.md` ("Player and controls").
**Round:** 3, after task 26 (it builds on selection and Space-to-interact). Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md` and task 26's report first.

## Goal
Play the whole game with a gamepad: move, fight, use items, manage the inventory and go through
the menus, with no mouse. This also prepares local co-op (task 33), where the second player
will usually hold a controller.

## Requirements
- **Movement:** the left stick moves the character directly (no click-to-move): every fixed step,
  turn the stick into a short move intent towards a nearby walkable point in that direction,
  following the `FloorGrid` (never walking off edges or through walls). Releasing the stick
  stops. Mouse and keyboard keep working as today; the last device used wins.
- **Targeting:** the right stick, or a shoulder button, cycles the selection (task 26) through
  nearby monsters and interactables, preferring what's in front of the character. A face button
  interacts (= Space), one attacks the nearest monster if nothing is selected.
- **Default layout** (rebindable): A interact/attack, X and Y weapon spells, LB/RB armor spells,
  B cancel/back, D-pad quick slots 1–4, RT throw (aim with the selection), Start pause, Select
  map, a long press on Select opens the inventory. Propose a layout if this one feels wrong in
  play and explain why.
- **Menus and windows:** every window (inventory, crafting, rune desk, shop, dialogue, map,
  pause, settings, main menu, profile names) works with the D-pad/stick and A/B. The UI already
  has keyboard navigation (`ui::widgets`); build on it. Text fields (profile names, bug report)
  need a simple on-screen keyboard or a fallback (e.g. a default name).
- **Button prompts:** key hints show gamepad buttons when the gamepad was used last.
- **Camera:** follows as today; optional small look-ahead in the stick direction.
- **Settings:** a gamepad section with rebinding, stick dead zone, and vibration on/off
  (rumble on hits taken, if Bevy's gilrs backend supports it on macOS; skip it if not).
- **Devices:** handle connecting and disconnecting a controller while playing (pause in
  single-player when the active controller disconnects).

## Done when
A full run (hub, greeter, floors, a shop, the inventory, the pause menu) can be played with only
a gamepad, mouse and keyboard still work, and the owner has tried it with their controller.
