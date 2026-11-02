# Task 14: Merchants & economy

**Owns:** `src/merchants/`, `examples/merchants_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy") first.

## Goal
Buying, selling and identification in cities (and the hub).

## Requirements
- Shop stock per merchant, rolled with `RunRng::for_floor(depth, "shop_<name>")`: cheap basics
  always, plus a random selection by tier (`difficulty::loot_tier`). Same seed ⇒ same stock.
- Prices from `difficulty::price(value, depth)`; selling gives a fraction.
- Shop window UI (this module owns it): buy, sell, identify a potion for a fee
  (writes `PotionIdentified`). Unidentified potions are sold/bought as "Unknown Potion".
- Tavern stock: food and drinks.
- Opened via a message/function the NPC task calls when the player picks "Trade".
- Unit tests: stock determinism, prices, buy/sell gold math.

## More stock
- Rune Ink (mark-up compared to brewing), backpacks, and runes (sold unread).

## Windows
- The shop window gets `ModalWindow` (freezes single-player, not co-op).

## Done when
Buying, selling and identification work with correct gold, and stock is stable per seed.
