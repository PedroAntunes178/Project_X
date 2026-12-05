# Task 51: The final boss and a second mini-boss

**Touches:**
- `src/enemies/` (two new behaviours);
- `src/content/monsters.rs`, `src/content/arenas.rs` and a new arena in `assets/arenas/`;
- models: `assets/models/`, `tools/blender/`, KayKit copies and `assets/models/LICENSES.md`;
- monster sounds in `src/content/sounds.rs`;
- docs: `docs/design/monsters.md`, and `docs/design/tower.md` if a rule changes.

**After:** 50. **Round:** 6, after task 50.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/monsters.md`, `docs/design/tower.md` and `docs/design/art.md` ("Rigs");
- `src/enemies/mod.rs`;
- the Stone Warden (`src/enemies/` and `assets/arenas/stone_warden.txt`) as the example to
  follow.

## Goal
- **A new final boss,** always on floor 20, with its own arena and moveset.
- **The Stone Warden** becomes a boss for around floor 10.
- **A second mini-boss,** so M2 has two.

## What to build
- **Proposals first:** propose two or three final-boss ideas to the owner, with a model,
  moveset, phases and arena for each. Wait for the owner's pick. KayKit options:
  - Mystery Monthly 5: Black Knight, Frost Golem, Combat Mech;
  - the Skeletons pack: a skeleton golem;
  - our own Blender model, made with `repose_biped.py`.
- **The final boss:**
  - its arena;
  - its moveset and phases, using the boss-slot rules for its advanced moves;
  - a victory when it dies (`RunEnded`);
  - ominous stairs and tavern hints.
- **The Stone Warden** joins the pool for the boss slot around floor 10.
- **The second mini-boss:**
  - propose one to the owner first;
  - it lives in the biome the Rat King doesn't favour, so both biomes have one;
  - it has a trick of its own (`monsters.md`).
- **Skinned or rigid:** humanoid bosses are skinned and play clips (`art.md`); others are rigid
  parts.
- **Docs:** update `monsters.md` (and `tower.md`) wherever the result differs.

## Owner checkpoints
- The proposals.
- Then a short capture of each fight.

## Done when
- Floor 20 always ends with the new final boss.
- The Stone Warden fights around floor 10.
- Both mini-bosses appear.
- The owner has seen the fights.
- All tests pass and clippy shows no warnings.
