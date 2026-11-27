# Task 36: Dash or roll

**Touches:** `src/core/races.rs` (how a race evades), `src/core/settings.rs` (the key and the
gamepad button), `src/core/difficulty.rs` (distances, cooldown), `src/player/` (input and the
movement itself), `src/combat/` (the immunity window), `src/animation/`
(the dash and roll motions), `src/ui/` (cooldown on the HUD, settings rebind list),
`src/content/races.rs`, `src/audio/` / `content/sounds.rs` (a whoosh), `docs/design/game-design.md`
("Player and controls").
**Round:** 4, after tasks 26 (controls), 27 (controller), 29 (races) and 37 (animation clips). Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md` and the reports of those tasks first.

## Goal
Press **Shift** to quickly evade: a short **dash** or a **roll**, depending on the character's
race, with a small cooldown. It makes fights more active and gives a way out of a bad spot.

## Decided
- **Per race:** the avian **dashes** (a quick, low glide), the orc does a **heavy shoulder roll**
  (shorter, a bit slower), human and tiefling **roll**.
- **Dodging:** the character is immune to hits for **0.2 s in the middle** of the motion, so
  timing matters.
- **Direction:** **towards the cursor** with mouse and keyboard; with a gamepad, the left stick's
  direction (or facing when the stick is idle).
- **Over the carry limit** (`Encumbered`): no dash or roll at all (a short refusal sound or
  toast).

## Requirements
- **Input:** Shift by default (rebindable), a gamepad button (B or a shoulder button; fit it into
  task 27's layout). It becomes a `DashIntent` (or similar) naming the player and a direction,
  in the right `api.rs`, so co-op keeps working.
- **Per race:** `RaceDef` says how the race evades (kind: dash / roll, distance, duration,
  cooldown, invulnerability window), as content data with defaults. Balance numbers in
  `difficulty.rs` if they are shared.
- **Movement:** a gameplay move in `FixedUpdate`, following the `FloorGrid`: it never crosses
  walls, `Void`, deep liquid, closed doors or cliffs; it stops early at an obstacle instead of
  failing. It cancels the current click-to-move path and attack windup; the character can't
  attack or cast during it. Sends `Teleported` only if it really jumps (it shouldn't).
- **Cooldown:** small (about 1–1.5 s, tune it), per player, shown on the HUD (a small ring or
  a slot next to the abilities). Pressing during the cooldown does nothing (maybe a short UI
  sound).
- **Clips:** if task 37 was approved, the roll can use KayKit's `Dodge_Forward` clip (sped up
  to the roll's duration) with the procedural layer on top.
- **Looks:** the animation module makes the dash (lean forward, a short trail or dust) and the
  roll (the body tucks and rotates once) from the gameplay movement, purely visual as usual.
  Footsteps pause during a roll; a whoosh sound plays.
- **Monsters** don't get it in this task, but keep it reusable (a monster could dash later).
- **Tests:** distance and blocking by walls/void, the cooldown, intents per player, the
  0.2 s immunity window, no dash while encumbered.

## Done when
Shift (or the gamepad button) dashes or rolls depending on the race, never through walls or off
the island, with a visible cooldown, and the owner has tried it in a fight.
