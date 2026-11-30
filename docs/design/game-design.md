# Project X — Game design

The single source of truth for *what* the game is. Task briefs in `docs/tasks/<phase>/`
describe *how* each piece gets built. When they disagree, this document wins; flag the conflict.

Inspirations: Albion Online, Pixel Dungeon, Hades, Tower of God, Danmachi.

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
  - **Mini-boss** around every floor ending in 7 (±1). It has no floor of its own: it lives on
    a normal floor, among the other monsters, somewhere in one of its zones.
  - **Boss** around every floor ending in 0 (±1).
  - The **last floor** is always the final boss (fixed). Beating it = victory.
- **Biomes:** each floor gets its own biome from the seed.
  - **Streaks:** a biome lasts 1–3 floors before a new one is rolled.
  - **Depth limits:** some biomes only appear within a range of floors.
  - **Depth changes contents, not the biome:** monsters, item rarity/strength, gatherables,
    hazards.
- **Habitats:** monsters and gatherable plants declare where they live (biome, from which
  depth, how common). A floor spawns only what lives in its biome at its depth, so a mermaid
  never shows up in a volcano. Declaring it on the monster (not the biome) lets a DLC add
  creatures to existing biomes.
- **Bosses:** the boss is picked first (random, no repeats in a run until the pool runs out),
  among those with a habitat allowed at that depth; the floor then takes one of the boss's
  biomes. If no boss fits, any boss is used in a neutral **Tower Arena**.
  Behaviour follows the **boss slot** (1st boss = basic moveset, 2nd = advanced...);
  stats follow the exact floor.
- **Boss arenas are hand-designed:** each boss has its own arena layout (a small text file in
  `assets/arenas/`: terrain, heights, boss start, entrances). The rest of the boss floor is a
  procedural approach leading up to the arena's entrances. The arena still goes through the grid
  distortion and the biome's blocks, so it looks like part of the tower.
- **Mini-bosses** are picked after the biomes, from those that live in the host floor's biome
  (no repeats until the pool runs out). If none lives there, that floor has no mini-boss.
- **Foreshadowing:** a boss floor doesn't look displaced: its biome starts 1–2 floors earlier,
  so the boss ends a 2–3 floor streak.
- **Boss warnings:** stairs down to a boss floor look ominous; the tavern hints roughly where the
  boss waits.
- **Cities (safe zones, save points):** take the biome of the floor below them. Contain:
  merchants (cheap basics, seeded stock, prices by depth, paid potion identification),
  cauldron and rune desk, tavern (food, drinks, boss hints), rune teacher (safe rune reading
  for a fee), healer.

## Floor shape and look
- **Floating islands:** each floor is an island hanging in the tower's dark central shaft; its
  edges and chasms drop into the abyss, which fades into fog.
- **Irregular grid ("dual grid", Townscaper's hex-derived quads):** a big hexagon of
  triangles, random pairs merged into quads, every shape subdivided into small quads and then
  relaxed, so cells are irregular four-sided shapes about 2 m across and 3 to 6 of them meet at
  a point. No cell is square and the floor never looks like a warped chessboard. Points carry
  the gameplay data (height level, terrain); the four-sided cells between them carry the
  visuals. The hexagon is only the canvas: the island inside it is shaped by the generator.
- **Height levels:** points have height levels (one level = a 1.6 m cliff). Floors are **flat
  by default**; a biome can switch levels on (`height_levels`), and then every room gets a
  level and walkways climb between rooms on ramps. Walking between levels needs a ramp/stairs
  point; otherwise a level change is a cliff that blocks movement. Higher ground blocks line of
  sight; standing on it lets you see over lower ground.
- **Terrain kinds:** ground, ramp, bridge, shallow liquid (a ford, slow), deep liquid and
  void/chasm (block movement, not sight), walls/ruins/pillars (block both), secret walls, locked
  doors, stairs. Liquids look different per biome (water, magma, corrupted data…) but behave the
  same; for M1 they are pure barriers (no damage).
- **Islands, rooms and walkways:** a floor reads like a place, not a field split by barriers.
  1. *Land from noise:* smooth noise sampled at every grid point; above the biome's threshold
     it's ground, the rest is abyss. That gives one or more natural-looking islands. More noise
     carves chasms, and bands and blobs of it become rivers and ponds.
  2. *Rooms:* placed at random on the land (never overlapping), each with a role: start,
     stairs (the farthest from the start), treasure (a dead end with chests), locked room,
     secret room, monster lair (more monsters, the mini-boss), station room (field stations, a
     campfire), plain rooms. Ruined rooms have broken walls around them.
  3. *Walkways:* pathfinding (A*-style, on the point graph) connects the rooms along the
     cheapest set of paths that reaches every room, plus a few extra loops. What a path crosses
     decides what's built: nothing on land, a bridge over the abyss, a ford or a bridge over
     liquid, a ramp up a level, a tunnel through rock. Bridges are one point wide.
  4. *Locked and secret rooms* have exactly one walkway, and its door (`LockedDoor` or
     `SecretWall`) sits in the room's wall where the walkway comes in, with wall on both sides
     and flat ground in front. Other walkways never cross them.
  5. Anything walkable that still can't be reached is connected or removed: no land you can see
     but never reach, unless it's clearly decorative.
- **Hand-made floors:** the hub, the city templates and the boss arenas are text templates
  painted onto the grid (each grid point takes the template cell under it; ramps and bridges
  that fall between points are repaired by the same connecting step). Cities and the hub mark
  **building footprints** (`H`) where buildings stand. A boss floor stamps the arena at the
  far end and builds the approach (islands, rooms, walkways) leading to its entrances.
- **Buildings you can walk into:** small rectangles of 2 m modules (walls, windows, one
  doorway, furniture), from text layouts in the content. **Kept** buildings stand only in safe
  zones: two houses on the hub; in cities the tavern, market hall, healer's house and rune
  study, each with its NPC inside facing the door (NPCs without a building keep a stall).
  Everywhere else buildings are **abandoned ruins** (cracked walls, scaffolding, some walls
  fallen into walkable rubble, a dirt floor), 1–2 per normal or boss floor in ordinary rooms,
  sometimes with monsters or a chest inside. No roofs: while a player is inside, the walls
  facing the camera sink to a low stub and rise again when everyone has left.
  Big furniture (beds, tables, shelves, the bar) blocks the grid points around it (`Furniture`:
  blocks movement, not sight), so you walk around it; candles and chairs don't. The doorway and
  the NPC's spot stay free, and no room is ever cut in two.
  The irregular grid is **fitted to the walls**: the grid points nearest each wall line move
  onto it (a meter at most, quads stay convex), so the wall points (`BuildingWall`: block
  movement and sight) make the walls exactly, and walking, sight, the map and the fog follow
  them. A building's pieces appear in the fog once ground around them has been explored.
- **Blender blocks:** each biome has a block set modelled in Blender as unit cubes: 5 shapes
  (one corner, edge, diagonal, inner corner, full) plus ramps, liquids, bridges and variants. For each cell
  and height layer, the cell's 4 corners pick a block and rotation (marching squares), and the
  block is bent into the cell's irregular shape. Wave function collapse picks variants and props
  for variety (looks only, never walkability). Starter blocks: `tools/blender/terrain_blocks.py`.
- **Rounded corners:** each point owns the quarter of each cell around it; outer corners are a
  quarter circle and inner corners have a quarter circle cut out (radius half a cell, so arcs
  meet the cell edges at their middles and join straight cliffs smoothly). One shared rule,
  `core::grid::cell_covered`, drives both the Blender blocks and `ground_height`. Cells next to
  bridges keep square quarters, matching the planks.
- **Ramps** slope smoothly in the two cells on either side of the edge between the ramp point
  and the one neighbour it leads to (one level up or down, `FloorGrid::ramp_partner`); every
  other cell steps at its middle. So a ramp is one straight strip from one level to the other
  with walls on its sides, never a tent. `FloorGrid::is_slope_quad` is the one rule both the
  terrain and `ground_height` use.
- **Shallow and deep liquid look different:** a ford (shallow liquid) is light and see-through,
  with a sandy bed just under its surface, reeds and stones; deep liquid is darker, nearly
  opaque, and lighter only along its shores.
- **Each biome has its own palette** (`BiomeDef::palette`): ground top, earth and rock of the
  cliffs, shallow and deep liquid, wood, foliage, stone props, an accent colour, the light of
  torches and crystals, the sky (the abyss and its fog), ambient light and the sun. Terrain,
  liquids, bridges and terrain props take their colours from it; monsters, players and items
  keep their own. Every colour has a name (`PaletteSlot`). glTF models follow the palette too:
  a Blender material named `palette_<slot>` (e.g. `palette_foliage_dark`) is repainted with that
  slot's colour, its grey saying how light (0.8 = exactly the colour), so one bush file is green
  in the Verdant Ruins and frost-blue in the Frost Caverns. The
  hub uses the Verdant Ruins palette; cities follow their biome. The look is soft and friendly
  (KayKit's Medieval Hexagon pack is the reference): grass with a thin lip over each cliff
  edge, then earth fading into rock, and the island's underside melting into the sky.
- **Each biome has its own generation rules** (`BiomeDef::layout`, `LayoutRules`): one
  generator, different numbers. Presets: `RUINS` (Verdant Ruins: grassy islands, rivers and
  ponds, ruined rooms), `CAVERNS` (Frost Caverns: everything between rooms is rock, so rooms and
  tunnels are cut into it; icy lakes and chasms crossed by bridges), `ARENA` (the Tower Arena:
  one big room ringed by the abyss). Parameters: noise scale and land threshold, room count
  and size, extra loops, walkway width, liquid, chasms, room walls, obstacles, rock, height
  levels, secret/locked room chances, prop density. Every parameter visibly changes the floor
  (a test checks it). Hazards (chasms, obstacles) grow with depth. Each biome also names its
  terrain style (block variants, props, WFC rules), so it looks distinct too.
- **Layout comes from gameplay, looks from blocks:** a seeded generator decides heights, terrain
  and spawns (and must pass the fairness check); blocks and WFC only decide how it looks.
- Generators work directly on the point graph (neighbours, flood fill, pathfinding, distances
  between point positions); gameplay code does the same (neighbours, paths, nearest point).

## Player and controls
- 4 characters, chosen on the character select screen (each card shows the turning model, race,
  starting stats, talent and a short description): the **Wanderer** (Human), the **Avian
  Swordsman** (Avian), the **Tiefling** (Tiefling) and the **Orc Raider** (Orc).
- **Races differ in shape, not in power.** Each race (`RaceDef`) has its own **starting stats**
  (all total 50) and an **inherent talent**: one or more stats gain XP faster, +30% in all.
  Stats grow to 999, so the starting points fade over a run and the talents keep each race's
  character. First numbers, to tune after playing:

  | Race (character) | Str | Tou | Agi | Dex | Mag | Talent (XP gain) | Feel |
  |---|---|---|---|---|---|---|---|
  | Human (Wanderer) | 10 | 10 | 10 | 10 | 10 | every stat ×1.06 | the all-rounder |
  | Avian (Avian Swordsman) | 8 | 6 | 16 | 12 | 8 | Agility, Dexterity ×1.15 | fast and precise, fragile |
  | Tiefling | 8 | 8 | 10 | 8 | 16 | Magic, Dexterity ×1.15 | the natural caster, good with thrown potions |
  | Orc (Orc Raider) | 16 | 14 | 6 | 7 | 7 | Strength, Toughness ×1.15 | hits hard, takes hits, slow |

  Every character starts with the greeter's kit. The run save and the leaderboard remember who
  was played.
- Weapons: **Sword** and basic **Staff**. Later, weapons branch into
  trees (Staff → Fire / Frost / Arcane Staff...); Bow later too.
- **Click-to-move** with the move button chosen in settings (left or right):
  click ground = walk there (A* path), click enemy = approach and auto-attack,
  click interactable = walk there and interact. You must be able to *get there*: a short walk
  must lead to the thing (no opening chests through walls or from the foot of a cliff), and
  walks stop beside chests, stations and NPCs instead of inside them. Pointing at something you
  can click shows its name; items on the ground show their own model or a loot bag, with a
  small marker floating above.
- **Select** with the other mouse button (right by default): click a monster, chest, NPC,
  station, loot or plant to select it; a ring shows under it (red on monsters, gold on things)
  and a hint says what the interact key will do. Click empty ground or press Esc to clear (Esc
  then doesn't pause). Each player has their own selection; it clears when the target dies or
  disappears, or the floor changes.
- **Interact (Space):** with a selected monster, walk up and attack it; with anything else
  selected (chest, NPC, station, door, stairs), walk there and use it. With nothing selected,
  use the nearest thing in reach (loot or a plant at your feet, a chest next to you, an NPC);
  nothing near → nothing happens. Space never walks across the map without a selection.
- **Spells and throws** aim at the selected monster when there is one (Q/W/E/D cast at it,
  F throws at it right away); otherwise at the cursor (F: throw mode, then click).
- **Dash or roll (Shift):** a quick evade towards the cursor (with a controller: along the
  left stick, or the way the character faces). How depends on the race (`DodgeDef`): the
  **avian dashes** (a quick, low glide, 4 m in 0.3 s), the **orc** does a **heavy shoulder
  roll** (2.5 m in 0.55 s, a slightly longer cooldown), **human and tiefling roll** (3 m in
  0.45 s). The character can't be hit for **0.2 s in the middle** of the motion, so timing
  matters; poison and burning still tick. The dodge follows the floor's points like a walk,
  only faster: never through walls, doors, deep water or off the island, it stops early at an
  obstacle. It cancels the walk, the attack and the cast; no attacking or casting during it.
  A small **cooldown** (about 1.2 s, per player) shows as a shaded "Roll"/"Dash" slot next to
  the abilities. **Over the carry limit** there is no dodging at all (a toast says so).
  Footsteps pause during it and a whoosh plays; a dash leaves a trail of dust, a roll turns
  the body over once (KayKit's `Dodge_Forward` clip with a somersault on top). First numbers:
  tune after playing.
- **Default keys (all rebindable):**

  | Key | Action |
  |---|---|
  | Q, W | weapon active spells |
  | E, D | armor active spells |
  | F | throw (at the selected monster, else click a target) |
  | 1–4 | potion/food quick slots |
  | Space | interact with the selection, or the nearest thing |
  | Shift | dash or roll towards the cursor |
  | M | map |
  | other mouse button | select (right if you move with left) |
  | I | inventory / character window |
  | Esc | close open window, else clear the selection, else pause |
  | F9 | bug report |

  Settings saved before Interact existed had the map on Space: the map moves to M and a toast
  says so once.
- **Controller (gamepad):** the whole game plays without a mouse. Mouse, keyboard and
  controller work side by side; the last one used wins, and key hints (HUD slots, selection
  hint) show controller buttons while the controller is in use.
  - **Left stick walks directly** (no click-to-move): every tick the character heads for a floor
    point one or two steps away in the stick's direction (relative to the screen), along the
    floor graph, so it never walks off an edge or through a wall. Releasing the stick stops.
    The camera looks a little ahead of where you walk.
  - **Targeting** uses the selection: LT cycles through nearby monsters and things (what's in
    front first, only what you can see), flicking the right stick selects what lies that way,
    clicking the right stick clears it (B too, if B isn't the dodge button). Spells and throws aim at the selected monster; without one, at the nearest
    monster in front (aim assist), else straight ahead. A with nothing selected and nothing in
    reach selects and attacks the nearest monster.
  - **Default layout (in-run buttons rebindable in Settings):**

    | Button | Action |
    |---|---|
    | A | interact with the selection or nearest thing; else attack the nearest monster |
    | X, Y | weapon active spells |
    | LB, RB | armor active spells |
    | RT | throw a quick-slot potion at the selection / nearest monster |
    | LT | next target |
    | right stick (flick) | select what lies that way |
    | B | dash or roll (along the left stick); in menus and windows: back / close |
    | right stick (click) | clear the selection |
    | D-pad up, right, down, left | quick slots 1–4 |
    | Start | pause (in menus: back / close) |
    | Select | map; hold for half a second: inventory |

  - **Menus and windows** (every one, also the shop, crafting, rune desk and dialogue): D-pad or
    left stick move the highlight to the nearest button that way, A presses it, B goes back or
    closes. Long lists scroll to the highlight. The controller can't type: a profile created
    with it gets the default name ("Adventurer 2"); the bug report needs a keyboard.
  - **Settings:** a Controller section with rebinding (Start cancels; Start, A in menus and B
    are fixed so nobody locks themselves out), stick dead zone, and vibration on/off (rumble
    when hit; Bevy can't rumble controllers on macOS, so it does nothing there).
  - Unplugging the controller in use pauses a single-player run.
- **Pause:** any time. In co-op, any player pausing pauses everyone, and everyone sees the pause
  screen. Game time stops (leaderboard time too). Background blurred (custom post-process
  shader; dark overlay fallback).
- **Windows freeze the game** (inventory, crafting, inscribing, shop, dialogue, full map): time
  and the leaderboard timer stop while one is open. In co-op too: a window stops the game for
  everyone, like the pause menu (changed 29 Nov 2026; task 33 had windows freeze single-player
  only). Station windows (cauldron, campfire, rune desk/stone) can't
  be opened with a hostile nearby; the inventory works anywhere.

## Local co-op (2–4 players, one machine)
- **Joining:** at character select, a controller joins with Start and the keyboard with J. Each
  player moves their own cursor (left/right), picks a character (any of them, also the same one)
  and readies with A or Enter; B or Esc un-readies, then leaves. The run starts when everyone is
  ready. Player 1 is whoever was there first. Alone, the screen works as in single-player.
- **One device per player:** the keyboard and mouse are one player, each controller another.
  Every player has a slot (Player 1–4) with a colour, and their own HUD panel along the bottom with
  their name, key or button labels and selection hint. Rumble goes only to the player who was
  hit. An unplugged controller pauses the run; the next free device that presses a button takes
  that player over (also how a continued co-op run hands out devices).
- **Camera: shared while close, split when apart.** One view follows the middle of the
  players still standing and zooms out a little (up to 20% further than the scroll-wheel zoom)
  to keep everyone on screen. Past that, the screen splits, but only between the players (or
  groups of players) that no longer fit together: every player is shown at a scaled-down copy
  of where they stand around the centre, and each part of the screen shows the camera of the
  nearest player (a "Voronoi" split). Two players: a line through the centre, perpendicular to
  the line between them, turning as they move. Three in a triangle: three wedges meeting in the
  middle; in a row: strips. Players standing together share one picture with no line between
  them (three players, two of them together: two parts). Splitting starts with every part
  showing the same picture, so nothing jumps; the dark lines fade in as the players part, and
  merging works the same way backwards. Downed players don't count. The mouse clicks through
  whichever part of the screen it is over. Teleports and new floors snap the cameras.
- **HUD:** one shared mini-map (top right) that zooms out to show every player. All the
  players' panels sit along the bottom: the width is shared out in equal columns in player order
  (Player 1 leftmost), each panel centred in its column and shrunk if it doesn't fit, so panels
  never overlap. Each panel has the player's name, health, gold, spells over quick slots.
- Floors are not bigger or harder for more players yet.
- **Windows** stop the game for everyone and open in the middle of the screen, as in
  single-player, with a banner at the top naming whose they are ("P2 · Orc Raider · Shop").
  They belong to the player who opened them: only the owner's device drives the window (the
  others' B and Start do nothing meanwhile). One window on screen at a time.
- **Falling:** a player at 0 health is *down* until the next floor: they lie where they fell,
  can't act, and get back up at the stairs with half their health when the others go down. The
  run ends only when every player is down at once.
- **Loot and gold:** whoever picks something up gets it; gold, the greeter's kit and the Tower Key
  are per player. Items change hands by selling and buying at a merchant (no direct trade yet).
  Saves keep every player's character and things; the leaderboard lists the whole party.
- **Leaving:** in the hub, the pause menu lets any player but Player 1 leave. With one player
  left the game is single-player again (every device drives that player).

## Skills (adventurer, not professions)
Learn by doing. Foraging, Potion Making, Cooking, Rune Reading, Rune Inscribing, and
proficiencies: Sword, Staff, Light Armor, Heavy Armor.
No woodcutting/mining. Out of scope: reading stars/nature, animal handling.

## Stats (grow from use, Danmachi-style)
Skills are what you *do*; stats are what your *body* becomes from doing it.

| Stat | Grows from | Affects |
|---|---|---|
| Strength | melee hits, carrying heavy loads | melee damage, carrying capacity |
| Toughness | taking damage | max health, damage reduction |
| Agility | dodging, moving in combat | move speed, attack speed |
| Dexterity | ranged hits, throwing | projectile/throw accuracy and range, critical hits |
| Magic | casting spells | spell power, shorter spell cooldowns |

- Values 0–999, shown with a grade every 100 points: I, H, G, F, E, D, C, B, A, S (900+).
- Growth uses level scaling and diminishing returns per source (no farming weak critters).
  Stats reset each run, like skills.
- **Effective stat** = trained + gear bonuses + temporary status bonuses (potions, food).
- **Requirements** (items and abilities) are checked continuously against effective stats.
  Unmet = inactive: an ability is greyed out, an item gives no bonuses/abilities/capacity.
  Potions and food can therefore temporarily unlock an advanced ability.
- No mana or stamina for now: abilities and attacks use cooldowns only. A cost field can be
  added later if combat feels like cooldown spam.

## Items and economy
- **Gathering:** herbs, berries, mushrooms and biome-specific plants; one click to pick up.
  Some recipes need biome-specific ingredients.
- **Materials** come from monsters, chests, ruins and merchants. No wood/stone/ore.
- **Armor and weapons** come from loot and merchants (no armor crafting); upgraded with runes.
- **Gold** is the currency.
- **Weight:** every item has a weight (keys, runes and gold ≈ 0). Capacity = base + Strength bonus
  + backpack. Above capacity you're encumbered (slower); above 1.5× you can't pick things up.
- **Backpacks:** an equipment slot (weapon, armor, backpack). Found or bought; some have
  requirements (Warrior's Pack: Strength; Magic Pocket: Magic).
- **Inventory / character window (I):** equipment, items with stats and weights, weight vs
  capacity, stats with grades, skills, known abilities. Unmet requirements shown in red.
- **Crafting stations:** the hub and every city always have a cauldron and a rune desk.
  Some normal floors have **field stations** (an ancient rune stone, an abandoned cauldron),
  each with its own tunable chance (start ~15%), preferring side rooms and secret rooms.
  Field stations are slightly worse: +1 Rune Ink per inscription, riskier blind inscribing,
  and half the crafting XP. Campfires can appear anywhere.
- **Potions** (cauldron): strong, instant. Brewing can fail (Potion Making vs recipe tier);
  a failed brew becomes a **Spoiled Brew**, a weak poison you know you made: throw it, coat your
  weapon with it, sell it, or (unwisely) drink it.
- **Weapon coating:** some potions can coat your weapon instead of being drunk or thrown.
  A Spoiled Brew gives "Poisoned Blade": your next 5 weapon hits poison the target. **Food** (campfire, anywhere; also sold in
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

## Abilities, runes and inscription
- **Abilities** (spells, sword techniques, passives) are definitions with: active or passive,
  what they fit (a weapon family, armor, or any for curses), tier, cooldown, requirements.
- **Runes are knowledge.** Reading a rune teaches its ability for this run ("known abilities").
  Reading above your Rune Reading level risks a mishap; the rune teacher reads safely for a fee.
  Reading doesn't consume the rune (sell it, or give it to a co-op friend).
  Unread runes show as "Unread Rune" with their tier and what they fit, not the ability.
- Other sources (NPCs, weapon-tree upgrades) can also teach abilities, never grant them directly.
- **Abilities only work when inscribed** into a matching empty slot of a weapon or armor, at a
  rune desk, paying **Rune Ink**. They belong to that item: a new weapon must be inscribed again.
  Overwriting a slot loses it on that item, but you still know the ability.
- **Rune Ink:** brewed at the cauldron (Potion Making XP), also sold in cities at a mark-up.
  Cost per inscription = base by ability tier, reduced by Rune Inscribing skill (minimum 1).
  Deeper biomes can provide better inks for higher-tier abilities later.
- **Blind inscribing** an unread rune: costs ink and consumes the rune. Chance depends on
  Rune Reading + Rune Inscribing vs tier. Outcomes: success (ability inscribed and now known),
  rune shatters, backfire (damage or a negative status), or **cursed slot** (a harmful passive
  until the rune teacher removes it for a fee).
- **Slots** (each item definition states its active and passive counts):
  - Weapons: up to 2 active + 1 passive, never more passive than active.
  - Armor (one piece): up to 2 active + 3 passive, never more active than passive.
    Basic armor has 0 slots.
- Max per character: 4 active abilities (Q W weapon, E D armor) and 4 passives.

## Exploration
- **Map:** mini-map + full map (M), from an explored-points bitmask per floor. Points are
  revealed by line of sight. Icons for seen stairs, chests, NPCs, doors.
- **Fog of war in 3D:** unexplored / out-of-sight areas are hidden or darkened in the world, so
  the isometric camera can't see into secret rooms.
- **Floor memory** (per floor, saved): explored points, opened chests/doors, found secrets,
  gathered plants.
- **Rooms to find:** every floor is a handful of rooms joined by walkways (see "Floor shape and
  look"): the stairs are usually in the room farthest from the start, the treasure room is a
  dead end, the lair holds the most monsters (and the mini-boss).
- **Secret rooms:** wall with a subtle hint; found by clicking it, the scroll, or (later) a rune.
- **Locked rooms** (Iron Key) and **locked chests** (Gold Key) hold better loot: orbs, runes.
- **Fairness:** a key is always reachable without passing through its own door; stairs are always
  reachable without secrets or keys; a floor with a Gold-Key chest always holds a Gold Key
  (lying in the open part of the floor), so every locked chest can be opened.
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
- **Credits:** a Credits button in the main menu opens a slowly scrolling list (mouse wheel,
  arrow keys, Page Up / Down, sticks or D-pad scroll by hand; Esc, Back or B return). The text
  lives in `src/ui/credits.rs`; `CREDITS.md` at the project root is generated from it, and a
  test keeps the two equal and checks every KayKit pack in `assets/models/LICENSES.md` is
  credited.
- **Font:** all text uses the full Fira Mono Medium (`assets/fonts/`, OFL), which the `ui`
  module puts in place of Bevy's built-in font at startup; Bevy's built-in subset lacks letters like ī and ņ, which
  names (profiles, credits) need.

## Dev tools
- **F9 bug report:** pauses, asks for a message, saves `bug_reports/<timestamp>/` with
  `screenshot.png`, `state.ron` and `report.md` (seed, depth, recent logs) so an agent can
  reproduce and fix the bug.

## Art
Gameplay code only attaches a `Model(ModelId)`; the `art` module turns it into a placeholder
primitive now and a Blender glTF (`ModelDef::gltf`) when one exists.
Conventions: 1 unit = 1 m, Y up, origin at the feet; held items (weapons) have their origin at
the grip. Characters expose `HandRightSocket` / `HandLeftSocket` nodes for held items.
`cargo run --example model_viewer` shows every registered model side by side
(`MODELS=chest,key` to pick some, `BIOME=frost` to paint them with a biome's palette).
**World objects** (gatherable plants, the campfire, chests, keys, the padlock) are built by
`tools/blender/world_objects.py`, partly from KayKit pieces: plants and rocks take the biome's
foliage and stone colours, while the things that matter keep their own (berries, mushroom caps,
chests, keys), so they read the same on every floor. A model part named `Flame` gets a
flickering light in the palette's light colour. **Doors** are terrain, not models: a
`LockedDoor` (with a padlock on each face) or an `OpenDoor`, a doorway whose door stands open.
Opening a door turns it into an `OpenDoor`, and floor memory brings it back as one, so an opened
door still looks open when you return. The ore node and the tree are modelled as decoration
(not gatherables) and not placed on floors yet.
**Items, stations and stairs** are built by `tools/blender/kaykit_props.py` from KayKit pieces
(copied into `assets/models/kaykit/props/`, see `assets/models/LICENSES.md`), with our own models
where KayKit has nothing that fits (the feather, the Past Knowledge Orb, the rat's tail and
crown). An item has one model, sized to be seen where it lies on the ground as loot; only weapons
are held (origin at the grip). Items keep their own colours on every biome. All potions share
one grey bottle, because potions are unidentified and their bottles shuffled every run: a model
per potion would give them away. The stairs down are a stairwell standing on the floor (the
terrain can't be dug into), with darker red stone and skull candles before a boss.
**Decoration** (pillars, ruins, boulders, rocks, grass, rubble, bushes and trees) is KayKit too,
baked into the terrain block set by `terrain_blocks.py` in greys the game paints with the
biome's palette; a tree's bark keeps its brown. Trees stand on wall points (they block the way
like boulders): leafy groves on Verdant floors, bare trees in the Frost Caverns.
**Humanoids are skinned** (KayKit's `Rig_Medium` skeleton), always: the four playable characters
(Wanderer, Avian Swordsman, Tiefling, Orc Raider), the NPCs, the
skeleton, the golem, the Rat King and the Stone Warden. Everything else (rats, slimes, floating
things, props) is built from **rigid parts** named after a rig template. See `rigs.md`.

**Armor and body types.** Characters have a **race**, and each race has a **body type**. Armor is
universal in gameplay (any race can wear any armor), but each armor has one *look* per body
type, since body shapes differ. Today all four races share the `medium` body (KayKit
`Rig_Medium`, all about the same size), so one look fits everyone; a race with a different
shape gets its own body type. Playable characters start **without armor** (the converted KayKit
models keep clothes and body parts such as horns, tails and crests, and lose helmets, plates and
packs). A look is a set of **overlay pieces** named after the body's rig parts (a chestplate named
`Body`, pauldrons `ArmLeft`/`ArmRight`, a helmet `Head`) that are attached to those parts when
worn (on a skinned body, to the bone that moves that part: `Body` is the `spine`), so they
animate with the body for free. Backpacks hang on a `BackSocket`, weapons sit in
`HandRightSocket`. Armor without a look for a body type yet still works, it just isn't shown.
Variety comes cheaply from tints per tier, and a faint glow per inscribed ability.
A few **special racial items** can only be worn by one race (`Requirement::Race`); normal
armor never has that restriction.

## Animation (hand-made clips with procedural motion on top)
- **Two layers for humanoids.** Kay Lousberg's hand-made **clips** are the base: idle, walk and
  run, attacks, a hit, death, gathering (pick up, dig, chop), using and throwing items,
  interacting, and a bit of life (the greeter waves when you come near, the tavern keeper works,
  a skeleton awakens when it notices you). **Procedural motion** stays on top for what must
  react to the game: smoothing, turning, leaning into speed and attacks, hit jolts, boss shakes,
  the head looking at things. Which clip a creature plays for what is content data (a clip set
  per model).
- **Gameplay leads, clips follow.** A walk plays faster or slower to match the real speed (no
  sliding feet; Agility changes speed), an attack clip is sped up so its blow lands exactly when
  combat's windup ends, and an attack while walking plays on the upper body only. Gameplay never
  waits for an animation.
- **Everything else is procedural:** rats, slimes, floating creatures and objects move from
  what the gameplay is doing (moving, attacking, getting hit, dying), with no clips.
- **Second-order dynamics (f, ζ, r):** every moving part follows its target with a small
  spring-like equation. f = how fast it reacts, ζ = how it settles (bouncy ↔ stiff),
  r = how it starts (eases in ↔ overshoots ↔ winds up first). Each creature has a
  **motion profile** (body, head, limbs), so a hare is snappy and the Stone Warden is heavy,
  just from different numbers.
- **Inverse kinematics (M1):** procedural creatures' feet are planted on the terrain and step
  when the body moves ahead; legs aim at (one-piece) or bend towards (two-piece, two-bone IK)
  their foot targets. (Skinned humanoids walk with their clips; floors are flat for now.)
- **Also:** body bob and lean, head turns, attack windups and swings, hit jolts,
  death collapse, chest lids, loot popping out, and the camera follow.
- **Purely visual:** animation moves the visual parts only, never gameplay positions. It can't
  affect gameplay, co-op sync or seeds.
- **Robust by design:** frame-time caps and sub-steps, a stability clamp, snapping on teleports,
  NaN guards, reach clamps in IK, joint limits, and a maximum distance between a visual and its
  entity. A global safety net restores any entity whose position becomes invalid and logs it
  (which also shows up in F9 bug reports).
- **Two clocks:** gameplay runs at a fixed 60 steps per second (identical on every machine,
  safe during hitches, ready for co-op); visuals run every frame and smooth over it.

## Audio
- **Music:** a looping theme per biome, plus hub, city and boss themes; crossfades when the floor
  changes; ducks while paused. M1: one loop per biome. Later: adaptive layers (calm / combat).
- **Ambience:** a background loop per biome (wind, drips, birds) and placed 3D sources
  (waterfalls, campfire crackle, cauldron bubbling).
- **Effects:** footsteps per terrain (driven by IK foot plants, so they match the walk; water
  splashes), swings, hits, spells, potions shattering, pickups, level-ups, UI clicks.
- **Data-driven:** sounds are definitions (`SoundDef`: files picked at random for variety,
  volume, pitch variation, 2D/3D, looping, category). Biomes name their music and ambience,
  monsters their attack/hurt/death sounds. Gameplay never plays sounds: the audio module reacts
  to the messages gameplay already sends (`PlaySound` for one-offs).
- **Volume sliders:** master, music, ambience, effects, UI.
- **Cosmetic randomness** (which variation, pitch) never uses the run's seeded RNG, so sound
  can't change a tower.
- **Assets:** CC0 placeholders for M1 (e.g. Kenney audio packs, sfxr-style effects), licenses in
  `assets/audio/LICENSES.md`; real music and sounds replace them later without code changes.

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
| Runes | 1–2 per weapon, 1 armor rune, 1 curse | 3 per weapon + 2–3 armor runes |
| Backpacks | basic, warrior's pack, magic pocket | + 1–2 more |
| Consumables | a few potions (throw + identify) | 3 potions, 3 dishes, 2–3 gatherables per biome |
| Armor | 1 light, 1 heavy | light + heavy, 2 tiers each |
| NPCs | greeter, merchant, healer, rune teacher, tavern keeper | same |

After M2: more floors and content (also as DLC), co-op, ghosts of dead characters, Blender models.
