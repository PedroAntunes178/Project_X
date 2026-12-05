# Task 54: Balance and feel

**Touches:** decided after the playtest. Likely:
- `src/core/difficulty.rs`;
- the numbers in `src/content/` (monsters, weapons, races, dodges);
- motion profiles;
- the proficiency formulas in `src/progression/`;
- docs: wherever a number in `docs/design/` changes (`combat.md`, `characters.md`,
  `progression.md`).

**After:** tasks 39–51, and the owner's playtest of the M2 build. **Round:** 7.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- the design docs whose numbers change;
- the playtest's bug reports in `bug_reports/` (read them from the main checkout).

## Goal
Tune the M2 build so it plays well from floor 1 to floor 20.

## Known items
- **Combat:** the Golem takes 5–8 hits; the staff is weak.
- **Bound monsters:** their arms don't bend and their feet slide.
- **The new characters' motion profiles:** the avian should feel snappier and the orc heavier.
- **Dodging:** the dash and roll numbers, and the move-speed gap between races.
- **Spell proficiency:** the curve and the tier limits (task 47) after a full run. Also the
  damage and armor that weapon and armor proficiency used to add, if task 47 left that for here.
- **Difficulty:** the curve down to floor 20 (task 50).
- **New weapons and spells:** how strong each one is, compared with the others.

## What to build
- **Agree the list:** go through the owner's playtest notes with the owner and agree on it.
- **Tune:** change the numbers, keeping them where they live (`core/difficulty.rs` for anything
  that grows with depth).
- **Fix the animation items** in `src/animation/` or the models.
- **Docs:** update the numbers in the design docs.

## Done when
- The agreed list is done, and the owner has played the result.
- All tests pass and clippy shows no warnings.
