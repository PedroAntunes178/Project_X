# Task 3: Harvesting + resource nodes

Owns: `src/harvesting/`, `examples/harvesting_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Trees, rocks, copper veins and herb patches that the player can harvest for items and skill XP.

## Requirements
- Helper `spawn_resource_node(commands, meshes, materials, NodeKind, position)` with a low-poly look per kind
  (cone+cylinder tree, grey rock, rock with orange bits, small green cluster), plus `Harvestable` + `Interactable`.
  World-gen will later call this for its spawn points; for now the demo spawns a few.
- On `InteractIntent`, find the nearest `Harvestable` in range of the actor. Harvesting takes time
  (e.g. 1.5s, shorter with higher skill level) and is cancelled if the actor moves away.
- On completion: write `ItemGained` (Tree→Wood, Rock→Stone, CopperVein→CopperOre, HerbPatch→Herb) and
  `SkillXpGained` (Woodcutting/Mining/Herbalism), decrement `remaining`, despawn (or show stump) when depleted.
- Simple feedback: the node shakes/scales while being harvested.

## Done when
In the demo, holding interact near a node gives items and XP messages (log them) until it is depleted.
