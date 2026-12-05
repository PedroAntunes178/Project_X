# NPCs

The people of the tower. The greeter waits on floor 0 ([tutorial.md](tutorial.md)); everyone else
lives in the cities.

**Code:** `src/npcs/`, `src/merchants/`.

## In the cities
- **Merchants:**
  - cheap basics, with stock that follows the seed;
  - prices that rise with depth;
  - paid potion identification ([items.md](items.md#potions)).
- **Healer:** heals for gold. Deeper cities charge more, and any healing costs at least 1 gold.
- **Tavern keeper:**
  - sells food and drinks;
  - gives rough hints about where the next boss waits ([tower.md](tower.md#bosses-and-mini-bosses)).
- **Rune teacher:**
  - reads runes safely for a fee;
  - removes curses for a fee ([runes.md](runes.md)).
- **Where they stand:** each one has a building (the tavern, the market hall, the healer's house,
  the rune study) and stands inside, facing the door. An NPC without a building keeps a stall.

## Talking
Talking to an NPC opens a dialogue window with choices. NPCs notice players who come near
([animation.md](animation.md)). In co-op the window belongs to the player who started the
conversation ([coop.md](coop.md#windows)).
