# Task 49: Spells for M2

**Touches:**
- `src/content/abilities.rs`, and the runes in `src/content/items.rs`;
- `src/combat/` (what each new spell does, including the turret);
- `src/runes/`, only if a spell needs something new there;
- `src/effects/`, if a spell needs a new status;
- spell sounds in `src/content/sounds.rs`, if needed;
- docs: `docs/design/runes.md` (only if a rule changes; the spell list itself lives in the
  content).

**After:** 47 (rune fits by weapon kind), 48 (the weapons). **Round:** 5.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/runes.md`, `docs/design/progression.md` ("Spell proficiency") and
  `docs/design/README.md` ("Scope");
- `src/content/abilities.rs`.

## Goal
Enough spells that every weapon kind fits at least three, with **fire, frost and arcane spells**
among them and the **Engineer's Wrench's turret**, plus 2–3 armor runes.

## Today
- **Spells:** Power Strike and Whirlwind (swords), Arcane Bolt and Frost Nova (staffs), and
  Stoneskin (an armor passive) and Battle Cry (an armor spell).
- **Curses:** two.
- **Task 48** adds the Bow's first spell.

## What to build
- **The list:** propose a spell list to the owner before building it. Each spell needs:
  - its name, tier and cooldown;
  - what it fits;
  - what it does.

  Share spells between kinds where it makes sense: a rune fits a list of kinds. One way to cover
  every kind:
  - **melee** (sword, axe, mace, wrench): Power Strike, Whirlwind, plus a shield bash or a
    cleave;
  - **staffs:** Arcane Bolt, Frost Nova, plus a fire spell (a fireball that sets targets
    burning);
  - **ranged** (bow, crossbow, rifle): the Bow's first spell, plus a volley and a piercing or
    explosive shot;
  - **the wrench:** the turret, a small allied turret that shoots nearby monsters for a few
    seconds;
  - **armor:** one more armor rune if useful (M2 asks for 2–3).
- **What spells do:** implement them, reusing statuses such as burning and frozen
  ([items.md](../../design/items.md#status-effects)).
- **The turret:**
  - It is placed where you cast it and never moves.
  - It shoots through combat like any attack (`DamageRequested`).
  - It despawns when its time runs out or the floor changes.
  - It isn't a monster, and monsters can't target it.
- **Spell proficiency** works for every new spell (task 47).
- **Where runes appear:** loot tables and merchants, by tier and depth.

## Owner checkpoints
- The spell list, before implementing.
- A short capture of the new spells.

## Done when
- Every weapon kind fits at least three spells, there are 2–3 armor runes, and fire, frost,
  arcane and the turret all work.
- All tests pass and clippy shows no warnings.
