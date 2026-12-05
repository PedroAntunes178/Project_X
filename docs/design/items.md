# Items and economy

What players carry, find, make and trade.

**Code:**
- `src/inventory/`, `src/chests/`, `src/effects/`, `src/crafting/`, `src/foraging/`,
  `src/merchants/`;
- the content in `src/content/`: `items.rs`, `food.rs`, `gatherables.rs`, `statuses.rs`,
  `stations.rs`.

## Gathering and materials
- **Plants:** herbs, berries, mushrooms and biome-specific plants. One click picks one up, and
  some recipes need a particular biome's plants. Where each plant grows is set by its habitat
  ([tower.md](tower.md#habitats)).
- **Easy to spot:** a soft circle on the ground marks each gatherable, so plants stand out from
  the grass around them.
- **Materials** come from monsters, chests, ruins and merchants. There is no wood, stone or ore
  to gather.

## Inventory
- **Equipment slots:** a weapon, armor and a backpack.
- **Weight:** every item has a weight; keys, runes and gold weigh next to nothing.
  - Capacity = base + Strength bonus + backpack.
  - Above capacity you're encumbered, which slows you.
  - Above 1.5× capacity you can't pick anything up.
- **Backpacks** are found or bought. Some have requirements: the Warrior's Pack needs Strength,
  the Magic Pocket needs Magic.
- **The inventory and character window (I)** shows:
  - your equipment;
  - your items, with their stats and weights;
  - weight against capacity;
  - your stats with their grades, your skills and your known abilities.

  Unmet requirements show in red.
- **Dropping:** any item can be dropped from the inventory. It lands on the ground next to you
  as loot that anyone can pick up.
- **Items explain themselves:** an item shows its tier and how it compares with what you carry
  or wear, so a second sword on the floor tells you whether it's worth taking.
- **Stacks and unique items:** unique items carry their own data: floor-bound keys, and weapons
  and armor with their inscribed abilities. Everything else stacks.
- **Gold** is the currency.

## Loot, chests and keys
- **Where gear comes from:** armor and weapons come from loot and merchants. Armor can't be
  crafted; gear gets better through inscribed runes ([runes.md](runes.md)).
- **Chests** hold loot that gets better with depth. Locked rooms and locked chests hold better
  loot: orbs and runes.
- **Keys:**

  | Key | Opens |
  |---|---|
  | Tower Key | the stairs on floor 0 ([tutorial.md](tutorial.md)) |
  | Iron Key | one locked door, only on the floor where it was found |
  | Gold Key | any locked chest |

  Where keys lie is in [floors.md](floors.md#fairness).

## Crafting
- **Stations:**
  - The tutorial island and every city always have a cauldron and a rune desk.
  - Some normal floors have **field stations** (an ancient rune stone, an abandoned cauldron),
    each with its own chance (around 15%), preferring side rooms and secret rooms.
  - Field stations are a little worse: +1 Rune Ink per inscription, riskier blind inscribing, and
    half the crafting XP.
  - Campfires can appear anywhere.
- **Potions** are brewed at a cauldron. They are strong and instant. Brewing can fail (Potion
  Making against the recipe's tier). A failed brew becomes a **Spoiled Brew**: a weak poison you
  know you made, which you can throw, coat your weapon with, sell, or (unwisely) drink.
- **Food** is cooked at a campfire. It gives long, mild buffs.
- **Rune Ink:** see [runes.md](runes.md#inscribing).

## Potions
- **Unidentified potions** show as "Unknown Potion" with grey liquid, and the same types stack.
  - Each run, bottle shapes are shuffled among the potion types, so unknown types can still be
    told apart.
  - You identify a potion by drinking it, throwing it, paying a merchant, or brewing it yourself.
  - Once a type is identified, every potion of that type shows its name and true colour (healing
    red, freezing ice-blue, fire amber, poison green or purple…).
  - Potion knowledge resets each run.
- **Drink or throw:** every potion has a drink effect and a thrown area effect. Drinking a
  freezing potion freezes you; throwing it freezes enemies in the splash. Thrown healing heals
  whatever it hits.
- **Weapon coating:** some potions can coat your weapon instead of being drunk or thrown. A
  Spoiled Brew gives "Poisoned Blade": your next 5 weapon hits poison the target.

## Status effects
One system handles every buff and debuff (frozen, burning, poison, slow, well fed…). Potions,
spells, monster attacks and food all use it.

## Special items
- **Past Knowledge Orb:** see [progression.md](progression.md#past-life).
- **Returning Feather:**
  - It takes about 3 s to use; damage cancels it, and it doesn't work in boss arenas.
  - It teleports you to the last visited city.
  - Walking down again replays the floors: the same layouts, respawned monsters, and chests and
    doors still open. The time counts on the leaderboard.
- **Cartographer's Scroll:** reveals the whole floor, including secret entrances.
