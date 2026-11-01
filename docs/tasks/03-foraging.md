# Task 3: Foraging

**Owns:** `src/foraging/`, `src/content/gatherables.rs` (new; add it to `content/mod.rs`),
`examples/foraging_demo.rs`.
**Round:** 3. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy") first.

## Goal
Biome plants (herbs, berries, mushrooms) that the player gathers with one click.

## Requirements
- Ingredient items (`ItemKind::Ingredient`) with placeholder models: 2–3 per M1 biome, e.g.
  Verdant Ruins: moss herb, sunberry; Frost Caverns: frost berry, pale cap mushroom.
  Add them to the biome bands in `content/biomes.rs` only via a note to task 2 (or a PR comment);
  your file exports the IDs.
- On `FloorGenerated`, spawn an entity per `SpawnKind::Gatherable` spawn that isn't in
  `FloorMemory::used_spawns`: `Gatherable`, `Interactable`, `Model`, `SpawnIndex`, `GridPos`.
- On `InteractIntent` targeting a gatherable within range: write `ItemGained` (amount bonus from
  Foraging level, using progression's formula once it exists) and `SkillXpGained` (foraging),
  mark the spawn used, play a small pop animation, despawn.
- **Demo:** a flat area with plants and a stand-in player.

## Done when
Plants appear per biome, gathering gives items and XP, gathered plants stay gone when the floor
is rebuilt with the same memory.
