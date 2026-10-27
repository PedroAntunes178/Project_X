# Task 6: Combat + weapons

Owns: `src/combat/`, `examples/combat_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Real-time combat for both players and monsters, driven by `AttackIntent`.

## Requirements
- Use the shared `core::components::Weapon` (kind, damage, cooldown, range) and reduce damage by `Armor` if present.
  Sword (and monster `Claws`): melee arc in front of the attacker. Bow: spawns a projectile that travels and hits the first valid target.
- Hits only affect entities with a hostile relationship (`Faction` rules: Player vs Hostile/Passive, Hostile vs Player).
- Apply damage to `Health`, write `DamageDealt`; at 0 health write `EntityDied` then despawn.
- Player kills write `SkillXpGained` (Swords/Archery) scaled with `difficulty::xp_scale(victim Level, attacker Level)`.
- Feedback: brief flash/scale on hit, simple swing/arrow visuals.
- Demo: a player-like attacker controlled by keys plus a few target dummies.

## Done when
Both weapons hit, respect cooldowns, kill targets, and emit the right messages.
