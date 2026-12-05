# The tower

The game is a descent through an inverted tower. Each floor is an environment the tower
conjures, a kind of illusion: grassy ruins on islands in a sea, frozen caves, an arena. Whatever
a floor looks like, the player is always inside the tower.

**Code:** `src/core/tower.rs` (the tower plan), `src/world_gen/`, `src/content/biomes.rs`.

## Floors
- **Floor 0** is the tutorial island ([tutorial.md](tutorial.md)).
- **Floors 1..N:** the number of floors (`TOTAL_FLOORS`) is configurable (see
  [Scope](README.md#scope)). The pattern repeats every 10 floors:
  - a **city** on every floor ending in 5;
  - a **mini-boss** around every floor ending in 7 (±1). It has no floor of its own: it lives on
    a normal floor among the other monsters, in the monster lair;
  - a **boss** around every floor ending in 0 (±1);
  - the **last floor** always holds the final boss. Beating it wins the run.

## Biomes
- Each floor gets its own biome from the seed.
- **Streaks:** a biome lasts 1–3 floors before a new one is rolled.
- **Depth limits:** some biomes only appear within a range of floors.
- **Depth changes contents, not the biome:** monsters, item rarity and strength, gatherables and
  hazards.
- **The biomes:** the Verdant Ruins and the Frost Caverns, plus the Tower Arena, a neutral arena
  for bosses that fit no biome. How each one's floors are shaped is in
  [floors.md](floors.md#biomes). How they look is in [terrain.md](terrain.md) and
  [art.md](art.md#palettes).

## Habitats
Monsters and gatherable plants declare where they live: their biome, from which depth, and how
common they are. A floor spawns only what lives in its biome at its depth, so a mermaid never
shows up in a volcano. Because the monster declares it (not the biome), a DLC can add creatures
to existing biomes.

## Bosses and mini-bosses
- **The final boss** is the same in every run and only ever waits on the last floor.
- **The other bosses** are picked first, at random among those with a habitat allowed at that
  depth, with no repeats in a run until the pool runs out.
  - The floor then takes one of the boss's biomes. If no boss fits, any boss fights in the Tower
    Arena.
  - A boss's behaviour follows its **boss slot**: the first boss of a run uses its basic moveset,
    the second an advanced one, and so on. Its stats follow the exact floor.
- **Mini-bosses** are picked after the biomes, from those that live in the host floor's biome,
  with no repeats until the pool runs out. If none lives there, that floor has no mini-boss.
- **Foreshadowing:** a boss floor doesn't look out of place, because its biome starts 1–2 floors
  earlier, so the boss ends a 2–3 floor streak.
- **Warnings:** the stairs down to a boss floor look ominous, and the tavern keeper drops hints
  ([npcs.md](npcs.md)).
- Movesets and arenas are in [monsters.md](monsters.md).

## Cities
Cities are safe zones and save points. A city takes the biome of the floor below it. Who lives
there is in [npcs.md](npcs.md), and its crafting stations are in
[items.md](items.md#crafting).
