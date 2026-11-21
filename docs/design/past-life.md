# Past life & Past Knowledge Orb

Each new run can recover a little of the previous life's experience, but only by finding
**Past Knowledge Orbs** (`ItemId("past_knowledge_orb")`, effect `Effect::RecallPastLife`) in
treasure chests. Runs stay fresh, yet the last life still matters.

## Rules
- **Only the most recent life counts** (per profile). When a character dies *or wins*, its record replaces
  the previous one. No stacking across lives (avoids slow permanent power creep).
- **Finite pool.** On death we save the past life's total XP per skill and per stat. That is the pool orbs draw
  from. Once a skill's pool is empty, orbs can't give more for it, so orbs can't be farmed.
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
    /// Total XP the past life earned in each skill (pool size, never changes).
    skill_xp: HashMap<SkillId, f32>,
    /// XP still available to recover per skill.
    remaining: HashMap<SkillId, f32>,
    /// Same for stats (total stat XP earned, and what's left to recover).
    stat_xp: HashMap<Stat, f32>,
    stat_remaining: HashMap<Stat, f32>,
}
```

## Where it is built
| Piece | When | Module |
|---|---|---|
| Orb item definition | Phase 0 (done) | `content/items.rs` |
| `PastLife` type, save on `RunEnded`, load per profile | Phase 1, task 11 | `persistence/` |
| Orb in chest loot, drop chance by distance to past death depth | Phase 2 | `chests/` + `difficulty.rs` |
| Using an orb: pick skill/stat, roll %, draw from pool, write `SkillXpGained`/`StatXpGained` | Phase 2 | `progression/` + `effects/` |
| Toast: "You remember your past life… +X Foraging XP" | Phase 2 | `ui/` |
