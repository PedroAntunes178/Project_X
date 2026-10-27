# Past life & Past Knowledge Orb

Each new run can recover a little of the previous life's experience, but only by finding
**Past Knowledge Orbs** (`ItemId::PastKnowledgeOrb`) in treasure chests. Runs stay fresh,
yet the last life still matters.

## Rules
- **Only the most recent life counts.** When a character dies, its record replaces the previous one.
  No stacking across many lives (avoids slow permanent power creep).
- **Finite pool.** On death we save the past life's total XP per skill. That is the pool orbs draw
  from. Once a skill's pool is empty, orbs can't give more for it, so orbs can't be farmed.
- **Partial refund.** Using an orb grants 15–25% (rolled with `RunRng`) of the past life's
  original XP in one skill, taken from the remaining pool.
- **Which skill.** Weighted random, favouring the skills the past life used most.
- **Where orbs appear.** Rare on early floors, more common the closer you get to the depth where
  the past life died. This rewards going back down there and ties in with the ghost feature later.
- No past life saved (first run ever) ⇒ chests never drop orbs.

## Data (saved to disk on death)
```rust
struct PastLife {
    character: CharacterClass,
    depth_reached: u32,
    /// Total XP the past life earned in each skill (pool size, never changes).
    skill_xp: [f32; SkillKind::ALL.len()],
    /// XP still available to recover per skill.
    remaining: [f32; SkillKind::ALL.len()],
}
```

## Where it is built
| Piece | Phase | Module |
|---|---|---|
| `ItemId::PastKnowledgeOrb` | 0 (done) | `core/items.rs` |
| Save `PastLife` on death (RON file), load at run start | 2 — run loop | integration (`core` or new `persistence/`) |
| Orb in chest loot tables, drop chance by distance to past death depth (formula in `difficulty.rs`) | 2 — floor content | chests / world content |
| Using an orb: pick skill, roll %, draw from pool, write `SkillXpGained` | 2 | `progression/` |
| UI toast: "You remember your past life… +X Mining XP" | 2 | `ui/` |
