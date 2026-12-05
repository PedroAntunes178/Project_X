# Task 45: Clicking, selecting and fighting back

**Touches:**
- `src/player/` (`input.rs`, plus a fight-back system);
- `src/ui/` (`hover.rs`, `selection.rs`, hints);
- `src/art/` (the outline look), and `src/core/settings.rs` if the right button gets a new job;
- docs: `docs/design/controls.md` ("Mouse and keyboard") and `docs/design/combat.md`
  ("Attacking").

**After:** — **Round:** 2.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/controls.md` and `docs/design/combat.md`;
- `src/player/input.rs` and `src/ui/selection.rs`.

## Goal
Clicking monsters and things should feel easy. The owner found it hard to click on objects and
monsters, and saw little use in the right button only selecting. Build what `controls.md`
describes:
- a click near something counts;
- whatever a click would pick is outlined first;
- left-click (the move button) selects as well as acting.

Add **fighting back** (`combat.md`).

## Today
- A click ray-casts the meshes under the cursor (`MeshRayCast`), so it must hit the model
  exactly.
- The move button walks, attacks a monster or uses a thing; the other button only selects (a
  ring and a hint).
- Hovering shows a name label (`ui/hover.rs`); nothing is outlined.
- An idle player who gets hit does nothing.

## What to build
- **A generous pick:** a click picks the nearest monster or usable thing within a radius around
  the cursor on screen (tune it; monsters may win over things). Put the choice in a pure function
  with tests. It works in every split-screen part.
- **The outline:** draw an outline around whatever the click would pick, before the click
  (inverted hull or a post-process pass). It has to read on every biome palette.
- **The move button selects too:** clicking a monster or thing also selects it (the ring and the
  hint), so Space and the spells follow it.
- **The other button:** try what it should do with the owner. Options: keep select-only, walk
  without acting (to slip past monsters), or something else. Set it in settings.
- **Fighting back:** a player with no order (not walking, attacking, casting, or in a window) who
  gets hit by a monster attacks it, until any new order. Downed players never fight back. It
  works the same for controller players.
- **Docs:** update `controls.md` and `combat.md` wherever the result differs.

## Owner checkpoints
A build to try, with the right-button options switchable in settings, before finishing.

## Done when
- Clicking near monsters and things works and outlines them.
- The move button selects, and the right button does what the owner picked.
- Fighting back works.
- The picking and fight-back rules are tested.
- All tests pass and clippy shows no warnings.
