# Task 26: Controls (select, interact, map key)

**Touches:** `src/core/settings.rs` (new bindings, keep old settings files loading),
`src/player/` (input), `src/map/view.rs` (only the key it listens to), `src/ui/` (selection
ring or highlight, key hints, the settings screen's rebind list), (the selection ring lives in `ui`;
`src/animation/` belongs to task 37 this round), `docs/design/game-design.md` ("Player and controls").
**Round:** 2. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and `src/player/input.rs` first.

## Goal
Make the second mouse button useful and add a keyboard way to act on things:
- the mouse button that doesn't move (right by default) **selects**;
- **Space interacts** with the selection, or with what's closest;
- **M** opens the map (Space used to).

## Requirements
- **Select** (the non-move mouse button): click a monster, chest, NPC, station, loot or
  gatherable to select it. A selection marker shows on it (a ring on the ground, an outline, or a
  small arrow; keep it readable over every biome). Click empty ground or press Esc to clear.
  The selection is per player (co-op later) and clears when the thing dies, despawns or the floor
  changes.
- **Interact (Space):**
  - with a selected monster: walk up and attack it (like clicking it today);
  - with a selected chest, NPC, station, door, stairs: walk there and interact;
  - with nothing selected: interact with the nearest thing in a small radius (pick up loot or a
    gatherable at your feet, open a chest next to you, talk to an NPC); if nothing is near,
    do nothing.
  Space never walks across the map to something far away without a selection.
- **Spells and throws** use the selection as their target when one exists (Q/W/E/D aim at the
  selected monster; F throws at it), falling back to today's behaviour otherwise.
- **Map on M**, rebindable like every key. Old settings files that bind the map to Space must
  still load (move the map to M if Space is now Interact, and tell the player once).
- Everything becomes intents as today (no new direct calls between modules). Add what is
  needed (for example a `SelectIntent` or a `Selected` component) to the right `api.rs`.
- **Keyboard focus:** hotkeys still ignore key presses while a text field has focus.
- Update the controls table in `docs/design/game-design.md` and the in-game key hints.

## Done when
Right-click selects with a visible marker, Space attacks, opens, picks up or talks as above,
M opens the map, settings can rebind all three, old settings files still load, and the first
floor test (`tests/first_floor.rs`) still passes.
