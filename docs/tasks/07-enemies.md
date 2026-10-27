# Task 7: Enemies + AI

Owns: `src/enemies/`, `examples/enemies_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Creatures and monsters that make floors alive, scaling with depth.

## Requirements
- Enemy definitions table: passive creature (e.g. "Moss Hare": wanders, flees when hit, drops `Hide`),
  aggressive melee monster (e.g. "Tower Rat"), one boss (e.g. "Stone Warden": two phases, faster at <50% HP).
- Spawn helper `spawn_enemy(commands, .., kind, position, depth)` applying `difficulty::monster_level` and
  `monster_stat_scale`; add `Faction`, `Health`, `Level`, a `core::components::Weapon` with `WeaponKind::Claws`
  (attack by writing `AttackIntent`), and `DespawnOnExit(AppState::InRun)`.
- AI state machine: Idle/Wander → Chase (player within aggro range) → Attack (in range) → back to Idle when the player escapes.
  AI moves by writing `MoveIntent` (same as the player).
- On `EntityDied` for an enemy: drop loot via `ItemGained` to the killer.
- Demo: flat arena with a stand-in player you can move, a few of each enemy.

## Done when
Passive creatures wander/flee, monsters chase and attack, the boss changes phase; stats differ by depth.
