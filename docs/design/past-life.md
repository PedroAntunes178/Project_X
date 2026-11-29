# Past life & Past Knowledge Orb

Each new run can recover a little of the previous life's experience, but only by finding
**Past Knowledge Orbs** (`ItemId("past_knowledge_orb")`, effect `Effect::RecallPastLife`) in
treasure chests. Runs stay fresh, yet the last life still matters.

## Rules
- **Only the most recent life counts** (per profile). When a character dies *or wins*, its record replaces
  the previous one. No stacking across lives (avoids slow permanent power creep).
- **Finite pool.** On death we save **90%** of the past life's total XP per skill and per stat
  (`difficulty::PAST_LIFE_POOL_FRACTION`). That is the pool orbs draw from. Once a skill's pool is empty, orbs can't give more for it, so orbs can't be farmed.
- **Never a gain.** The pool is smaller than what was earned, and orb XP ignores race talents
  (×1.15 on talented stats), so dying on floor 1 on purpose and recovering with orbs, run after
  run, always loses XP.
- **Co-op: one joint pool.** The past life of a co-op run is every player's XP added together.
  An orb doesn't say whose XP it holds: player 1 may recover what player 2 trained.
- **Partial refund.** Using an orb grants 15–25% (rolled with `RunRng`) of the past life's
  original XP in one skill **or stat**, taken from the remaining pool.
- **Which skill or stat.** Weighted random, favouring what the past life trained most.
- **Where orbs appear.** Rare on early floors, more common the closer you get to the depth where
  the past life died (rewards going back down there; ties in with ghosts later).
- No past life saved (first run on a profile) ⇒ chests never drop orbs.

## Data (saved to disk on death, per profile)
```rust
struct PastLife {
    character: CharacterId,
    depth_reached: u32,
    /// 90% of the XP the past life earned in each skill (pool size, never changes).
    /// In co-op: all players' XP added together.
    skill_xp: HashMap<SkillId, f32>,
    /// XP still available to recover per skill.
    remaining: HashMap<SkillId, f32>,
    /// Same for stats (total stat XP earned, and what's left to recover).
    stat_xp: HashMap<Stat, f32>,
    stat_remaining: HashMap<Stat, f32>,
}
```

## How it works in the game
- **Drop chance.** `chests/open.rs` passes the active profile's `PastLife::depth_reached` to
  the loot roll (`difficulty::past_knowledge_orb_chance`): 30% on that floor, 15% two floors
  away, 5% ten floors away. No profile, no past life, or a pool already used up ⇒ no orbs.
- **Using an orb.** `effects` refuses the orb (and keeps it: "Your past life has nothing more to
  teach you") when there is nothing left to recall. Otherwise it is used up and `effects` writes
  `RecallPastLifeRequested`. `progression` (`past_life.rs`) picks a skill or stat with XP left,
  weighted by the past life's original total, rolls 15–25% of that total (capped at what is
  left) and writes `SkillXpGained` / `StatXpGained` (no diminishing returns, and stat XP is
  divided by the user's race talent so the talent doesn't apply) plus the fact
  `PastLifeRecalled`.
- **Randomness.** `RunRng::fork("past_life_orb_<XP left in the pool>")`: the label changes with
  every orb, so the same seed and the same pool always give the same result (also after
  "Continue"), with no counter to save.
- **The pool.** `persistence` reads `PastLifeRecalled`, takes the amount out of
  `PastLife::remaining` / `stat_remaining` and writes `past_life.ron` at once (in the same fixed
  tick, so the next orb sees the smaller pool). Quitting or starting a new run doesn't refill it;
  only the next death (or victory) replaces the whole record.
- **Toast.** The UI shows "You remember your past life… +45 Foraging XP" for `PastLifeRecalled`.
- **Co-op.** At the end of a run `persistence` builds one `PastLife` per player and adds them
  together (`PastLife::merge`; the depth is the deepest reached). The drop chance, the refusal
  check, the draw and the pool all use that joint pool, whoever opens the chest or uses the orb.
  Still to do with task 33: each player's stats should count from their own character's starting
  stats (today every player uses the run's character).

## Where it is built
| Piece | When | Module |
|---|---|---|
| Orb item definition | Phase 0 (done) | `content/items.rs` |
| `PastLife` type, save on `RunEnded`, load per profile | Phase 1, task 11 (done) | `persistence/` |
| Orb in chest loot, drop chance by distance to past death depth | Phase 2, task 32 (done) | `chests/open.rs` + `difficulty.rs` |
| Refuse (keep) the orb when there is nothing left to recall | Phase 2, task 32 (done) | `effects/` |
| Using an orb: pick skill/stat, roll %, draw from pool, write `SkillXpGained`/`StatXpGained` | Phase 2, task 32 (done) | `progression/past_life.rs` |
| Shrink the pool and save `past_life.ron` on every orb | Phase 2, task 32 (done) | `persistence/` |
| Toast: "You remember your past life… +X Foraging XP" | Phase 2, task 32 (done) | `ui/toasts.rs` |
| Joint co-op pool (all players' XP added together), pool = 90% of earned XP | Phase 2, task 32 (done) | `core/profiles.rs`, `persistence/` |
| Each co-op player's own starting stats in the pool | With task 33 (co-op) | `persistence/` |
