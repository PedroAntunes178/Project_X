# Project X: design

Project X is a 3D low-poly roguelite. You descend an inverted tower of randomly generated floors
as an adventurer: gather, brew, cook, inscribe runes, fight, and see how deep, and how fast, you
get. Death ends the run; beating the final boss wins it. Every run feels different: seed-based
floors, biomes, bosses and potion appearances. It plays with real-time combat and an isometric
camera, with click-to-move or a controller, alone or with up to three friends on one screen.

Inspirations: Albion Online, Pixel Dungeon, Hades, Tower of God, Danmachi.

## The docs
These docs are the source of truth for what the game is, one doc per component:

| Doc | What it covers |
|---|---|
| [tower.md](tower.md) | The tower: floors, biomes, habitats, bosses, cities |
| [floors.md](floors.md) | How a floor is shaped: grid, land and separators, heights, rooms, walkways, buildings, fairness |
| [terrain.md](terrain.md) | How the terrain looks: blocks, cliffs, ramps, bridges, water, decoration |
| [exploration.md](exploration.md) | The map, the fog of war, floor memory, secret rooms |
| [tutorial.md](tutorial.md) | Floor 0: the tutorial island, the greeter, the kit, the training dummy |
| [controls.md](controls.md) | Mouse, keyboard and controller; selecting; pause and windows |
| [characters.md](characters.md) | The playable characters and their races |
| [progression.md](progression.md) | Skills, stats, spell proficiency, the past life |
| [combat.md](combat.md) | Weapons, attacking, dashing and rolling, death |
| [monsters.md](monsters.md) | Monsters, bosses, mini-bosses and their arenas |
| [items.md](items.md) | Items, inventory, loot, keys, crafting, potions, food, status effects |
| [runes.md](runes.md) | Spells, passives, runes and inscription |
| [npcs.md](npcs.md) | The people in cities |
| [coop.md](coop.md) | Co-op: joining, devices, the shared camera, windows, falling |
| [online.md](online.md) | Online co-op: host and guests, connecting, what travels, who decides |
| [menus-and-saves.md](menus-and-saves.md) | Menus, profiles, saves, the leaderboard, credits |
| [art.md](art.md) | Models, palettes, rigs, armor looks |
| [animation.md](animation.md) | Hand-made clips under procedural motion |
| [audio.md](audio.md) | Music, ambience and sound effects |
| [modding.md](modding.md) | Content packs: the base game, DLC and mods; IDs, load order, versions |

## How the docs are kept
- **Design, not status.** A doc describes the game as it is designed: its rules, numbers and
  looks. Some of it may not be built yet.
- **Current only.** Nothing that no longer applies stays in a doc. Docs keep no history; git has
  it.
- **Said once.** Each thing is described in the one doc it belongs to, and the other docs link
  to it.
- **No code walkthroughs.** How the code does something belongs in the code's doc comments; a
  doc only names the modules that build it. The rules for writing code are in `CLAUDE.md`.

## Scope
The first full version, milestone M2:

| | M2 |
|---|---|
| Floors | the tutorial island + 20 |
| Cities | floors 5 and 15 |
| Bosses | 2: around floor 10, and the final boss on floor 20 |
| Mini-bosses | 2 |
| Monsters | 4 hostile + 1–2 passive |
| Biomes | 2 (plus the Tower Arena) |
| Characters | 4 |
| Weapons | tier 1: Sword, Staff, Bow; higher tiers: Knight's Sword, Mage's Staff, Axe, Mace and Shield, Crossbow, Sniper Rifle, Engineer's Wrench |
| Runes | at least 3 spells for every weapon kind (fire, frost and arcane spells among them) + 2–3 armor runes |
| Backpacks | 4–5 |
| Consumables | 3 potions, 3 dishes, 2–3 gatherables per biome |
| Armor | light and heavy, 2 tiers each |
| NPCs | greeter, merchant, healer, rune teacher, tavern keeper |
| Release | a demo build for macOS, Linux and Windows |

Beyond M2: more floors, biomes and content (also as DLC), and online co-op.

## Bug reports
F9 pauses the game, asks for a message and saves `bug_reports/<timestamp>/`. It holds
`screenshot.png`, `state.ron` and `report.md` (seed, depth, recent logs), so the bug can be
reproduced.
