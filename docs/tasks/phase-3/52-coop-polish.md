# Task 52: Couch co-op polish

**Touches:** decided after the playtest. Likely:
- `src/core/difficulty.rs` (party size);
- monster spawns in `src/enemies/`;
- `src/ui/` (windows and HUD in co-op);
- `src/player/devices.rs`;
- docs: `docs/design/coop.md`.

**After:** 39 (window owners), 50 (twenty floors), and a co-op playtest of the M2 build.
**Round:** 7.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/coop.md` and `docs/design/controls.md`;
- the playtest's bug reports in `bug_reports/` (read them from the main checkout).

## Goal
Make couch co-op feel good on the M2 build, from what the owner finds when playing it with two to
four players.

## What to build
- **The playtest:** first, go through the owner's co-op playtest reports with the owner, and
  agree on the list.
- **Party size:**
  - Ask whether floors should grow with the party: more monsters, tougher monsters, or more loot.
  - Today floors are the same for any number of players (`coop.md`).
  - If yes, put the numbers in `core/difficulty.rs`, and keep them depending only on the seed
    and the party size.
- **Windows and HUD:** fix what the playtest shows. Task 39 already gives each window to the
  player who opened it.
- **Docs:** update `coop.md` wherever the result differs.

## Done when
- The agreed list is done.
- `coop_first_floor` and all other tests pass, and clippy shows no warnings.
