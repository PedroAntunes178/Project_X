# Task 44: Tutorial island

**Touches:**
- `src/world_gen/hub.rs`, plus `town.rs` or `stamp.rs` if needed;
- `src/npcs/` (`tutorial.rs`, `rules.rs`, `talk.rs`, `dialogue.rs`);
- `src/content/structures.rs` (the greeter's house);
- `src/content/monsters.rs` and `src/enemies/` (the training dummy);
- `src/ui/` (the move hint);
- a KayKit copy for the dummy in `assets/models/kaykit/` and `assets/models/LICENSES.md`;
- `tests/first_floor.rs`, `tests/coop_first_floor.rs`;
- docs: `docs/design/tutorial.md`.

**After:** 39 (window owners), 40 (generator), 41 and 42 (water and bridge looks), 48 (the Bow).
**Round:** 5.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/tutorial.md`, `docs/design/controls.md` and `docs/design/coop.md`;
- `src/world_gen/hub.rs`, `src/npcs/tutorial.rs` and `src/npcs/rules.rs`.

## Goal
Make floor 0 the tutorial island that `tutorial.md` describes:
- two islands joined by a bridge, from the run's seed, always with the same content;
- a move hint for every player;
- new lessons for Space, picking up items and the training dummy;
- a kit that gives the same things as the tutorial.

The owner's sketch: a round start island with the greeter's house, a bridge north over the
water, and a bigger crescent-shaped island, framed by clouds.

## Today
- **Floor 0** is a fixed hand-made template (`HUB` in `hub.rs`, fixed grid seed
  `HUB_GRID_SEED`). It has a meadow, two houses, a pond with a little bridge, the camp in the
  middle and the stairs on a walled terrace up a ramp.
- **Lessons** (`tutorial.rs`): Gather, Brew, Read, Inscribe and Fight. Fight is ticked by killing
  something.
- **The greeter** (`talk.rs`, `dialogue.rs`) offers the Sword or the Staff, with the tutorial or
  the kit.
  - The tutorial gives the weapon and a rune at the start, then the starter items, gold (20 + 25
    bonus) and the Tower Key at the end.
  - The kit gives the weapon, the starter items, 20 gold and the Tower Key, but no rune and no
    ink.

## What to build
- **The island:**
  - Generate floor 0 with task 40's generator, seeded by the run, with constraints: exactly two
    islands, one bridge between them, the Verdant Ruins' look, and passive critters only.
  - The greeter's house goes on the start island, and the greeter waits near the arrival point.
  - Spread the camp (cauldron, rune desk, campfire), the dummy, the ingredients and the stairs
    over both islands, so the tutorial leads across the bridge.
  - The floor must pass validation, and the same seed must give the same island.
- **The move hint:** every player, tutorial or not, sees how to walk as soon as they arrive, with
  their own device's control. In co-op it shows in that player's HUD panel. It goes away after a
  few steps.
- **Lessons:** add Space (the quick action), picking up an item from the ground, and the dummy
  (an attack, a spell and a throw) in place of today's kill. The other lessons stay.
- **The training dummy:** KayKit has one (`Mystery Monthly Series 6/.../Trainingdummy_Base`).
  - Copy it, and register it as a creature with no AI that never attacks.
  - It must not die. Give it a huge health pool that refills after every hit, so combat needs no
    change.
  - It stays after the tutorial.
- **The kit = the tutorial:**
  - One shared list in `rules.rs` gives both the same things: the weapon, the tutorial's rune and
    the Rune Ink to inscribe it, the starter items, the same gold, and the Tower Key.
  - The kit's weapon is not inscribed (`runes.md`).
- **The Bow** joins the greeter's choices, next to the Sword and the Staff. Its tutorial rune is
  the Bow's first spell (task 48).
- **Tests:**
  - update `first_floor` and `coop_first_floor`: the kit path, the Tower Key, the stairs, each
    player's own kit;
  - test that the kit and the finished tutorial give the same things.
- **Docs:** update `tutorial.md` wherever the result differs.

## Owner checkpoints
- Screenshots of the island for three seeds, before the lessons are done.
- Then a short capture of a full tutorial run.

## Done when
- Floor 0 is the two-island tutorial island and passes validation on every seed.
- The lessons, the move hint, the dummy and the kit work, in single-player and in co-op.
- The owner has seen the screenshots and the capture.
- All tests pass and clippy shows no warnings.
