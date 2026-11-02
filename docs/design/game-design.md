# Project X — Game design

The single source of truth for *what* the game is. Task briefs in `docs/tasks/` describe *how*
each piece gets built. When they disagree, this document wins; flag the conflict.

Inspirations: Albion Online, Pixel Dungeon, Tower of God, Danmachi.

## Core idea
Descend an inverted tower of randomly generated floors as an adventurer: gather, brew, cook,
inscribe runes, fight, and see how deep (and how fast) you get. Death ends the run; beating
the final boss is a victory. Each run feels different: seed-based floors, biomes, bosses and
potion appearances.

## Tower structure
- **Floor 0 (hub):** fixed layout, passive creatures. A greeter NPC offers the tutorial or a
  preset kit; the weapon (Sword or Staff) is chosen here. The stairs down need the **Tower Key**,
  earned by finishing the tutorial or included in the preset kit.
- **Floors 1..N:** `TOTAL_FLOORS` is configurable (M1 = 10, M2 = 20, final game: more).
  The pattern repeats every 10 floors:
  - **City** on every floor ending in 5.
  - **Mini-boss** around every floor ending in 7 (±1).
  - **Boss** around every floor ending in 0 (±1).
  - The **last floor** is always the final boss (fixed). Beating it = victory.
- **Biomes:** each floor gets its own biome from the seed.
  - **Streaks:** a biome lasts 1–3 floors before a new one is rolled.
  - **Depth limits:** some biomes only appear within a range of floors.
  - **Depth changes contents, not the biome:** monsters, item rarity/strength, gatherables,
    hazards, via depth bands in the biome definition.
- **Bosses and mini-bosses:** random per boss floor, no repeats in a run until the pool runs out.
  Behaviour follows the **boss slot** (1st boss = basic moveset, 2nd = advanced...);
  stats follow the exact floor. The arena uses the floor's biome.
- **Boss warnings:** stairs down to a boss floor look ominous; the tavern hints roughly where the
  boss waits.
- **Cities (safe zones, save points):** take the biome of the floor below them. Contain:
  merchants (cheap basics, seeded stock, prices by depth, paid potion identification),
  cauldron and rune desk, tavern (food, drinks, boss hints), rune teacher (safe rune reading
  for a fee), healer.

## Player and controls
- 1 character (Wanderer). Weapons: **Sword** and basic **Staff**. Later, weapons branch into
  trees (Staff → Fire / Frost / Arcane Staff...); Bow later too.
- **Click-to-move** with the move button chosen in settings (left or right):
  click ground = walk there (A* path), click enemy = approach and auto-attack,
  click interactable = walk there and interact.
- **Default keys (all rebindable):**

  | Key | Action |
  |---|---|
  | Q, W | weapon active spells |
  | E, D | armor active spells |
  | F | throw (then click a target) |
  | 1–4 | potion/food quick slots |
  | Space | map |
  | Esc | close open window, otherwise pause |
  | F9 | bug report |
- **Pause:** any time. In co-op, any player pausing pauses everyone. Game time stops
  (leaderboard time too). Background blurred (custom post-process shader; dark overlay fallback).

## Skills (adventurer, not professions)
Learn by doing. Foraging, Potion Making, Cooking, Rune Reading, Rune Inscribing, and
proficiencies: Sword, Staff, Light Armor, Heavy Armor.
No woodcutting/mining. Out of scope: reading stars/nature, animal handling.

## Items and economy
- **Gathering:** herbs, berries, mushrooms and biome-specific plants; one click to pick up.
  Some recipes need biome-specific ingredients.
- **Materials** come from monsters, chests, ruins and merchants. No wood/stone/ore.
- **Armor and weapons** come from loot and merchants (no armor crafting); upgraded with runes.
- **Gold** is the currency.
- **Potions** (cauldron, hub/cities): strong, instant. **Food** (campfire, anywhere; also sold in
  taverns): long, mild buffs.
- **Unidentified potions:** shown as "Unknown Potion" with grey liquid. Same types stack.
  Each run, bottle shapes are shuffled among potion types, so unknown types can be told apart.
  Identify by drinking, throwing, paying a merchant, or brewing it yourself. Once identified,
  every potion of that type shows its name and true color (healing red, freezing ice-blue,
  fire amber, poison green/purple...). Knowledge resets each run.
- **Throwing:** every potion has a drink effect and a thrown (area) effect. Drinking a freezing
  potion freezes you; throwing it freezes enemies in the splash. Thrown healing heals whatever
  it hits.
- **Status effects:** one system for buffs and debuffs (frozen, burning, poison, slow,
  well fed...), used by potions, spells, monster attacks and food.
- **Special items:**
  - **Past Knowledge Orb:** see `past-life.md`.
  - **Returning Feather:** ~3 s channel, cancelled by damage, not usable in boss arenas.
    Teleports to the last visited city. Walking down again replays the floors (same layout,
    monsters respawn, opened chests/doors stay opened). The time counts on the leaderboard.
  - **Cartographer's Scroll:** reveals the whole floor, including secret entrances.
- **Keys:** Tower Key (floor 0 stairs), Iron Key (one locked door, only on the floor where it was
  found), Gold Key (any locked chest).
- **Unique items** (floor-bound keys, weapons/armor with inscribed runes) carry their own data;
  everything else stacks.

## Runes and spells
- **Rune Reading:** reading a rune above your skill risks a mishap (backfire, curse, wrong spell,
  shattered rune); chance depends on skill vs rune tier. The rune teacher reads safely for a fee.
- **Rune Inscribing:** put a learned spell into an item's rune slot. Runes fit a weapon family
  (staff spells, sword techniques) or armor.
- **Slots** (each item definition states its active and passive counts):
  - Weapons: up to 2 active + 1 passive, never more passive than active.
  - Armor (one piece): up to 2 active + 3 passive, never more active than passive.
    Basic armor has 0 slots.
- Max per character: 4 active spells (Q W weapon, E D armor) and 4 passives.

## Exploration
- **Map:** mini-map + full map (Space), from an explored-tiles bitmask per floor. Tiles are
  revealed by line of sight. Icons for seen stairs, chests, NPCs, doors.
- **Fog of war in 3D:** unexplored / out-of-sight areas are hidden or darkened in the world, so
  the isometric camera can't see into secret rooms.
- **Floor memory** (per floor, saved): explored tiles, opened chests/doors, found secrets,
  gathered plants.
- **Secret rooms:** wall with a subtle hint; found by clicking it, the scroll, or (later) a rune.
- **Locked rooms** (Iron Key) and **locked chests** (Gold Key) hold better loot: orbs, runes.
- **Fairness:** a key is always reachable without passing through its own door; stairs are always
  reachable without secrets or keys.
- **Seed check:** when a run starts, the tower plan and every floor are generated and validated
  up front; bad random seeds are logged and skipped (a seed given with `SEED=` only warns).

## Saves, menus, leaderboard
- **Main menu:** simple, Hades-like.
- **Profiles:** 3 slots. Each has its own past life, stats and settings, plus one resumable run.
- **Saving:** only on floor entry (seed, depth, player state, floor memory, potion knowledge).
  Floors are rebuilt from the seed.
- **Local leaderboard:** deepest floor and time (excluding pauses), plus seed, character,
  weapon, cause of death. Sorted by depth, then time; victories rank highest.
- **Death** saves the past-life record (see `past-life.md`).

## Dev tools
- **F9 bug report:** pauses, asks for a message, saves `bug_reports/<timestamp>/` with
  `screenshot.png`, `state.ron` and `report.md` (seed, depth, recent logs) so an agent can
  reproduce and fix the bug.

## Art
Gameplay code only attaches a `Model(ModelId)`; the `art` module turns it into a placeholder
primitive now and a Blender glTF (`ModelDef::gltf`) when one exists.
Conventions: 1 unit = 1 m, Y up, origin at the feet; held items (weapons) have their origin at
the grip. Characters expose `HandRightSocket` / `HandLeftSocket` nodes for held items.
`cargo run --example model_viewer` shows every registered model side by side.

## Content architecture
All content is definitions in registries, referred to by small IDs (`ItemId("sword")`). The base
game is one content pack (`src/content/`); a DLC is another. Unique behaviour (boss movesets,
spells) lives in code and is named by the definition. Definitions may move to `.ron` files later.

## Milestones
| | M1: vertical slice | M2: first target |
|---|---|---|
| Floors | hub + 10 | hub + 20 |
| Cities | floor 5 | floors 5, 15 |
| Bosses | 1 (final, floor 10) | 2 (10 ±1, final 20) |
| Mini-bosses | 1 (7 ±1) | 2 |
| Monsters | 2 hostile + passive | 4 hostile + 1–2 passive |
| Biomes | 2 | 2 |
| Character / weapons | Wanderer / Sword + Staff | same |
| Runes | 1–2 per weapon, 1 armor rune | 3 per weapon + 2–3 armor runes |
| Consumables | a few potions (throw + identify) | 3 potions, 3 dishes, 2–3 gatherables per biome |
| Armor | 1 light, 1 heavy | light + heavy, 2 tiers each |
| NPCs | greeter, merchant, healer, rune teacher, tavern keeper | same |

After M2: more floors and content (also as DLC), co-op, ghosts of dead characters, Blender models.
