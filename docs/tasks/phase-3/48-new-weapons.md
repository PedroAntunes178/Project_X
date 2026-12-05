# Task 48: New weapons

**Touches:**
- the weapons section of `src/content/items.rs`;
- `src/core/items.rs`, only if an attack needs something new;
- `src/combat/` (how each kind attacks; the shield);
- clip sets in `src/content/characters.rs` and `src/animation/`;
- `tools/blender/kaykit_props.py`, KayKit copies in `assets/models/kaykit/` and
  `assets/models/LICENSES.md`;
- `src/content/abilities.rs` and the runes in `src/content/items.rs` (the Bow's first spell);
- loot tables in `src/chests/`, and merchant stock;
- docs: `docs/design/combat.md` ("Weapons"), `docs/design/art.md`, and
  `docs/design/animation.md` (clip files).

**After:** 47 (weapon kinds, rune fits). **Round:** 4.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/combat.md`, `docs/design/runes.md`, `docs/design/art.md` and
  `docs/design/animation.md`;
- the weapons section of `src/content/items.rs`;
- `src/combat/attack.rs` (melee arcs and projectiles).

## Goal
The weapons `combat.md` lists, as tiers rather than trees:
- the **Bow**, a tier-1 starting weapon;
- higher tiers: the **Axe**, the **Mace and Shield**, the **Crossbow**, the **Engineer's
  Wrench** and the **Sniper Rifle**, next to today's Knight's Sword and Mage's Staff.

## Today
- **Weapons:** the Sword and the Staff (tier 1), and the Knight's Sword and the Mage's Staff
  (tier 2).
- **Attacks** are a melee arc or a projectile (`AttackStyle`).
- **Clips:** `Rig_Medium_CombatRanged.glb` isn't copied yet.

## What to build
- **Tiers:**

  | Tier | Weapons |
  |---|---|
  | 1 | Bow |
  | 2 | Axe, Mace and Shield, Crossbow |
  | 3 | Engineer's Wrench, Sniper Rifle |

  Propose stats for each weapon: damage, range, cooldown, attack style, requirements, and spell
  and passive slots. Weapons don't train, so stats, requirements and tier are what set them
  apart (`combat.md`): make each one a real choice. The owner may change the tiers.
- **How each attacks:**
  - The **Axe**: slow, wide arcs.
  - The **Mace and Shield**: steady hits, and the shield (in `HandLeftSocket`) takes some of the
    damage while it is equipped.
  - The **Crossbow** and the **Rifle**: projectiles. The rifle is slow, hard-hitting and
    long-range.
  - The **Wrench**: a melee tool. Its turret is a spell (task 49).
  - No ammo for any of them.
- **Models** (copy, don't edit the KayKit originals):
  - KayKit Adventurers 2.0: the `bow`, `axe_2handed`, `crossbow_2handed` and `engineer_Wrench`;
  - Mystery Monthly 6: `Cleric_Mace` with `Cleric_Shield`, and `Marksman_Rifle`;
  - pick others from Fantasy Weapons Bits if they read better.

  Each sits right in the hand in `model_viewer`.
- **Clips:** copy `Rig_Medium_CombatRanged.glb` for bows, crossbows and rifles. Two-handed and
  ranged weapons play fitting attack clips.
- **The Bow's first spell:** a tier-1 spell that fits bows, so the greeter can teach it (task
  44). Task 49 adds the rest.
- **Where weapons appear:** loot tables and merchant stock, by tier and depth. Tier 3 should be
  deeper than floor 10.
- **Docs:** update `combat.md`, `art.md` and `animation.md` wherever the result differs.

## Owner checkpoints
- `model_viewer` screenshots of every character holding each new weapon.
- A short capture of each weapon's attack.

## Done when
- Every weapon above exists with its model, clips, attack and loot placement.
- The owner has seen the screenshots and the capture.
- All tests pass and clippy shows no warnings.
