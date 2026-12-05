# Task 47: Spell proficiency and rune fits

**Touches:**
- `src/core/`: items (weapon kinds), abilities (what a rune fits), save data;
- `src/progression/` (spell proficiency, its formulas in `api.rs`, and removing the weapon and
  armor proficiency bonuses);
- `src/combat/` (spell power uses spell proficiency; weapon damage and armor lose the proficiency
  bonus);
- `src/runes/` (fit checks);
- `src/content/` (`items.rs`, `abilities.rs`, `skills.rs`);
- `src/ui/` (the character window);
- `src/persistence/` (saves, the past life);
- `CLAUDE.md`, only to change an example that names a removed function;
- docs: `docs/design/progression.md` ("Spell proficiency") and `docs/design/runes.md`.

**After:** — **Round:** 3.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/progression.md`, `docs/design/runes.md` and `docs/design/combat.md`
  ("Weapons");
- `src/progression/skill_bonuses.rs`, `src/core/abilities.rs`, `src/core/items.rs` and
  `src/combat/rules.rs`.

## Goal
The design the owner settled on:
- **Weapons and armor don't train.** They differ by their stats, requirements and tier.
- **Spells train.** Each spell has a proficiency that belongs to the character and carries over
  to any item with the same spell. It never stops growing, but the casting item's tier smoothly
  limits how much of it counts.
- **Runes list the weapon kinds they fit** (and whether armor takes them), instead of fitting a
  weapon family.

## Today
- **Weapon and armor skills:** Sword, Staff, Light Armor and Heavy Armor are proficiency skills
  (`content/skills.rs`). Weapon hits and worn armor train them. `weapon_damage_multiplier` and
  `armor_bonus` (`progression/skill_bonuses.rs`) add damage and armor.
- **Fit:** an ability fits `AbilityFits::Weapon(proficiency)`, `Armor` or `Any`.
- **Spells** have no proficiency.

## What to build
- **Remove weapon and armor proficiency:**
  - the four skills, their training, and `weapon_damage_multiplier` and `armor_bonus`;
  - their tests, and their lines in the character window.

  Trained characters lose that bonus, so tell the owner how much damage and armor change at
  typical levels. Then either fold some of it into the weapon and armor stats, or leave it to
  task 54, as the owner prefers. `CLAUDE.md` names `progression::api::weapon_damage_multiplier`
  as an example of a pure formula: pick another.
- **Weapon kinds:** every weapon definition gets a kind (sword, staff, bow, axe, mace, crossbow,
  rifle, wrench).
- **What a rune fits:** an ability lists the weapon kinds it fits and whether armor takes it.
  Curses fit anything. Move today's abilities over: the sword ones fit swords, and the staff ones
  staffs. Inscribing checks the list.
- **Spell proficiency:**
  - It is stored per spell on the character, and casting trains it.
  - It raises the spell's power. The limit set by the casting item's tier (the weapon for Q and
    W, the armor for E and D) rises smoothly with the tier.
  - Passives have none.
- **Formulas:** keep them pure functions with tests (growth, the tier limit, carrying over).
  First, show the owner a small table of spell power against proficiency for tiers 1–3.
- **UI:** the character window shows each known spell's proficiency and how much of it the
  current item lets count.
- **Saves:**
  - Old saves must still load; the four removed skills are dropped.
  - Ask the owner whether spell proficiency counts in the past life like a skill.
- **Docs:** update `progression.md` and `runes.md` wherever the result differs.

## Owner checkpoints
- The curves table, and how much damage and armor the removed bonuses were worth, before wiring
  them in.
- A short look at the character window at the end.

## Done when
- No weapon or armor proficiency is left.
- Spells train and carry over as `progression.md` describes, and runes fit by weapon kind.
- Old saves load.
- The formulas are tested.
- All tests pass, including `first_floor` and `coop_first_floor`, and clippy shows no warnings.
