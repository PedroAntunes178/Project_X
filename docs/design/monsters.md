# Monsters and bosses

Creatures live on every floor: passive critters, hostile monsters, a mini-boss now and then, and
a boss every ten floors. Where each one lives, and how bosses are picked, is in
[tower.md](tower.md).

**Code:** `src/enemies/`, `src/content/monsters.rs` (the roster, with each monster's habitat and
behaviour), `src/content/arenas.rs`, `assets/arenas/`.

## Ranks
- **Critters** are passive. They wander and run away from players. The tutorial island has only
  critters.
- **Monsters** are hostile, and each follows a behaviour:
  - a **chaser** notices a player within its aggro range, chases, attacks, and walks home when it
    gives up;
  - a **kiter** shoots from range and backs off when a player gets close.
- **Mini-bosses** are tougher monsters with a trick of their own, such as calling for help as
  their health drops.
- **Bosses** have special attacks and phases. A boss's moveset grows with its boss slot
  ([tower.md](tower.md#bosses-and-mini-bosses)).

## Fighting monsters
- **Monsters use the players' rules.** They walk the same floor graph, attack through the same
  combat, and take damage the same way ([combat.md](combat.md)). A monster that gets hit is
  provoked by whoever hit it.
- **Loot:** monsters drop materials and sometimes gold or items when they die, given to whoever
  landed the killing blow ([items.md](items.md)).
- **Depth:** monsters grow tougher deeper in the tower.

## Arenas
- **Hand-designed:** each boss has its own arena, a small text file in `assets/arenas/` giving
  the terrain, heights, the boss's start and the entrances.
- **The approach:** the rest of a boss floor is a procedural approach leading to the arena's
  entrances ([floors.md](floors.md#hand-made-floors)).
- **The look:** the arena still goes through the grid's distortion and the biome's blocks, so it
  looks like part of the tower.

## Looks and motion
Humanoid monsters are skinned KayKit-style models that play clips; all other creatures move
procedurally ([art.md](art.md#rigs), [animation.md](animation.md)).
