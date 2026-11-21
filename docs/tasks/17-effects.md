# Task 17: Status effects & consumables

**Owns:** `src/effects/`, `src/content/statuses.rs`, potions/tools sections of
`src/content/items.rs`, `examples/effects_demo.rs`.
**Round:** 2. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy") first.
Study `core/status.rs`.

## Goal
One system for every buff and debuff, and for using items: drink, eat, throw, use tools.

## Requirements
- **Status system:** `ApplyStatus` → add/refresh in `StatusEffects` (document stacking rules);
  tick timers (virtual time); implement every `StatusBehavior`; expose helpers other modules use
  (`is_immobilized`, `move_speed_multiplier`, `damage_multiplier`). Visual hint per status
  (tint/particles placeholder).
- **Effects:** a function applying `Effect`s to a target (heal, damage, status; `RevealFloor`,
  `ReturnToCity`, `RecallPastLife` forwarded via messages to their owners).
- **Using items:** `UseItemIntent` → potions (drink effects), food, tools (channel time,
  cancelled by damage; Returning Feather: not in boss arenas, sends `TravelRequested` to
  `plan.last_city_at_or_above`). Write `ItemConsumed` so inventory removes the item.
- **Throwing:** `ThrowItemIntent` → arc projectile; on landing, apply `PotionInfo::thrown` to
  everything within `splash_radius` (allies and enemies).
- **Identification:** drinking or throwing an unidentified potion identifies it
  (`PotionKnowledge::identified`, `PotionIdentified`).
- M1 content: 3–4 statuses (frozen, burning, poison, well fed) and 3 potions (healing, freezing,
  fire), plus the feather and scroll.
- **Demo:** a player with potions and dummies; keys to drink, throw, eat.

## Stat boosts
- `StatusBehavior::StatBoost(stat)` adds `potency` to `Stats::status` while active (recompute
  `Stats::status` from all active statuses each frame). This is how a strength potion can
  temporarily unlock an ability.
- Add a strength potion (or food) to the M1 content to demonstrate it.
- Throwing sends `StatXpGained` (Dexterity).

## Poison, charges and coating
- Status DoT damage sends `DamageDealt { kind: DamageKind::Status, .. }`.
- `ActiveStatus::charges`: hit-based statuses end at 0 charges (or when time runs out).
- `StatusBehavior::OnHitApply`: on each `DamageDealt` of kind `Attack` whose source has such a
  status, apply the listed status to the target and use up one charge.
- `CoatWeaponIntent`: apply the potion's `coating` effects to the user (e.g. Poisoned Blade,
  5 charges), then write `ItemConsumed`. Potions with an empty `coating` can't be used this way.

## Clocks
- Status timers and damage over time run in `FixedUpdate`.

## Done when
Statuses tick and expire, drinking and throwing apply the right effects and identify potions,
the feather channel works and can be interrupted.
