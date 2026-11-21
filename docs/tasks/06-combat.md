# Task 6: Combat + abilities

**Owns:** `src/combat/`, weapons section of `src/content/items.rs`, `examples/combat_demo.rs`.
**Round:** 2. Read `CLAUDE.md` and `docs/design/game-design.md` ("Player and controls",
"Runes and spells") first.

## Goal
Real-time combat for players and monsters, driven by intents.

## Requirements
- `AttackIntent` with `AttackTarget::Entity`: move into range (send `MoveToIntent`), then attack
  on cooldown until the target dies or another order arrives. `AttackTarget::Point`: one attack.
- Styles from `WeaponStats::style`: `Melee` = arc check in front of the attacker;
  `Projectile` = spawn a projectile (`Model`) that travels and hits the first valid target.
- Valid targets by `Faction` (Player ↔ Hostile/Passive; never Neutral). Damage reduced by `Armor`.
  Apply to `Health`, write `DamageDealt`; at 0 write `EntityDied`, then despawn (players: write
  `RunEnded` instead of despawning).
- **Don't send weapon-proficiency XP:** progression already gives it from your `DamageDealt`
  (kind `Attack`) and `EntityDied` messages. Use progression's pure formulas for damage
  (`crate::progression::weapon_damage_multiplier`, stat effects) and read `ActiveGear`
  (`core::equipment`) to know if the weapon's inscribed abilities work.
- **Abilities:** `UseAbilityIntent` looks up the rune in the equipped item's slot and runs the
  spell behaviour by name (`RuneInfo::spell`). Provide the spell framework (cooldowns, casting)
  and 1 basic spell per weapon for testing; task 10 adds the rest.
- Skip entities with an `Immobilized` status; apply `DamageDealt` multipliers from statuses.
- **Demo:** a player stand-in with Sword/Staff toggle and target dummies.

## Stats and requirements
- Basic attack damage scales with effective Strength (melee) or Dexterity/Magic (staff);
  attack cooldown shortens with Agility; ability power/cooldown with Magic. Use progression's
  formulas.
- Abilities: an inscription only works if the ability's `requirements` are met **right now**
  (`stats::requirements_met`, effective stats) and the item itself is active. Otherwise the
  ability is unavailable (the UI greys it out). Same for passives.
- Send `StatXpGained`: Strength for melee hits, Dexterity for projectile hits, Magic for casts.

## Damage kinds
- Set `DamageDealt::kind` (`Attack` for basic attacks, `Ability`, `Thrown`). On-hit statuses
  like Poisoned Blade are handled by the effects module from `Attack` hits; combat doesn't need
  to know about them.

## Clocks and animation hooks
- Combat runs in `FixedUpdate`. Cooldowns use fixed time.
- Write `AttackStarted { attacker, aim, windup_secs }` when an attack begins (players and
  monsters), before the hit lands; the animation module plays the windup and swing from it.
- Projectiles always have a maximum lifetime and range, and despawn when they leave the floor
  (`FloorGrid::ground_height` returns `None`).

## Done when
Both weapons hit, respect cooldowns and factions, kill targets, emit the right messages; a test
spell can be cast with Q.
