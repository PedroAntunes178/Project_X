# Task 32: Past life, completed

**Touches:** `src/progression/` (using an orb), `src/chests/open.rs` (orb chance by past death
depth), `src/ui/` (the toast), `src/persistence/` (only if the remaining pool isn't saved yet),
`docs/design/past-life.md`.
**Round:** 4. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and `docs/design/past-life.md`
first.

## Goal
Finish the Past Knowledge Orb: it drops more often near where the last life died, and using it
gives back part of that life's experience.

## Already done
- `PastLife` (per profile, saved on `RunEnded`) in `core::profiles`, saved by `persistence`.
- The orb item, `Effect::RecallPastLife`; `effects` writes `RecallPastLifeRequested` when an orb
  is used. **Nobody reads it yet.**
- `difficulty::past_knowledge_orb_chance(depth, past_death_depth)`; the loot roll takes
  `LootContext::past_death_depth`, but `chests/open.rs` passes `None` (marked "Phase 2").

## Requirements
- **Drop chance:** pass the active profile's past life death depth to the loot roll. No past
  life → no orbs (already in the formula).
- **Using an orb** (progression reads `RecallPastLifeRequested`): pick a skill *or* stat,
  weighted by how much the past life trained it, among those with XP left in the pool; roll
  15–25% of that skill's *original* total with `RunRng` (a forked stream); take it from the
  remaining pool (never more than what's left); grant it as `SkillXpGained` / `StatXpGained`.
  If the whole pool is empty, the orb is not used up and the player gets a message.
- **Saving the pool:** the remaining pool must be saved, so orbs can't be farmed across runs
  (check `persistence` already writes `PastLife::remaining` back to the profile).
- **Toast:** "You remember your past life… +X Foraging XP" (the skill's or stat's name).
- **Co-op:** each player's orb uses the profile of the player who used it; for now local co-op
  shares one profile, so note how this should work later.
- Tests: drop chance near/far from the death depth, the pool shrinking and running out, no
  orbs without a past life, same seed same result.
- Update the table at the end of `past-life.md`.

## Done when
Orbs drop more often near the last death depth, using one gives XP from the past life's pool,
the pool runs out, and the toast shows what was recovered.
