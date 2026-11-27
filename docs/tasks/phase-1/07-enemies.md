# Task 7: Enemies + bosses

**Owns:** `src/enemies/`, `src/content/monsters.rs`, `examples/enemies_demo.rs`.
**Round:** 3. Read `CLAUDE.md` and `docs/design/game-design.md` ("Tower structure") first.

## Goal
Creatures, monsters, mini-bosses and bosses that make floors alive, scaling with depth.

## Requirements
- M1 content: 1 passive critter (hub/wildlife, drops a material), 2 hostile monsters (one per
  biome), the Rat King mini-boss and the Stone Warden boss (replace placeholders freely).
  Every monster declares its `habitats` (biome, from depth, weight). Bosses' habitats also decide
  their boss floor's biome. Placeholders exist (Moss Hare, Moss Crawler, Frost Wisp, Rat King,
  Stone Warden): replace or extend them. Validation requires at least one normal monster in
  every biome on every floor it can appear on.
- **Boss arenas:** every boss needs a hand-designed arena in `assets/arenas/<boss>.txt`, registered
  in `src/content/arenas.rs` (format in `src/core/arena.rs`; the Stone Warden's exists). Design
  the arena for the boss's moves: cover, pillars, high ground, liquids. Validation checks it.
- **Mini-bosses** don't get a floor of their own: the plan puts them on normal floors whose biome
  they live in, and world_gen spawns them among the other monsters. Give each a habitat in the
  biomes where it should appear.
- On `FloorGenerated`, spawn every `SpawnKind::Monster`: `Model`, `Faction`, `Health`/`Level`
  scaled with `difficulty::monster_level`/`monster_stat_scale`, `Weapon(def.attack)`,
  `MoveSpeed`, `StatusEffects`, `DespawnOnExit(AppState::InRun)`.
- AI behaviours by name (`MonsterDef::behavior`): wander/flee (critters), melee chaser
  (idle → chase within aggro range → attack → give up), plus the boss behaviours.
  AI moves with `MoveToIntent` and attacks with `AttackIntent`, exactly like the player.
- **Bosses:** behaviour depends on the **boss slot** from the `FloorPlan` (slot 0 = basic moveset,
  slot 1+ = advanced: extra attacks, an extra phase); stats depend on the exact floor.
  At least 2 phases for the Stone Warden.
- On `EntityDied`: drops via `ItemGained` / `GoldGained` to the killer.
- **Demo:** an arena with a stand-in player and one of each monster; key to switch boss slot.

## Clocks and motion
- AI runs in `FixedUpdate`. Give every monster a `MotionProfile` that fits it (the Stone Warden
  is `HEAVY`, critters `SNAPPY`) and register its model with the right `RigTemplate`
  (see `docs/design/rigs.md`). Your Blender models (rat, skeleton, slime, golem…) already follow
  the templates.

## Sounds
- Monsters can name `MonsterSounds` (attack, hurt, death); leave `NONE` until task 20 has
  sounds to point at. Never play sounds yourself.

## Round 2 is merged
- Monsters attack through combat like players (`AttackIntent`); to deal special damage (boss
  slams, area attacks) send `DamageRequested`. Combat handles death and loot timing: drop loot on
  `EntityDied`.
- Movement: send `MoveToIntent`; the player module's movement system moves every entity with
  `MoveSpeed`. Use `core::motion::facing_rotation` to face targets.

## Done when
Critters flee, monsters chase and attack, the boss changes phase and plays differently in slot 1.
