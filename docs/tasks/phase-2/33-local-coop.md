# Task 33: Local co-op (players and input)

**Touches:** `src/core/` (a player slot / input device component, `GameMode` switching),
`src/player/` (spawning several players, input per device), `src/ui/` (joining, per-player
HUD, windows per player), `src/persistence/` (saving several players), `src/progression/`,
`src/inventory/` only where they assume one player, `tests/` (a two-player end-to-end test),
`docs/design/game-design.md` (co-op section).
**Round:** 5, after task 27 (controllers). Task 34 (camera) follows. Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md` and the co-op rules in `docs/design/game-design.md` first.

## Goal
Two to four players on one machine: one on mouse and keyboard, the others on controllers (or
everyone on controllers). Local only; online co-op is decided later. The architecture rules
already keep that door open: keep following them.

## What's already prepared
- Gameplay reads intents that name their player; systems loop over `With<Player>`.
- `GameMode` (single-player / co-op): windows freeze single-player only; the pause menu pauses
  everyone. (Since task 34, windows freeze co-op too.)
- The map's sight is shared by all players; the HUD has player rows.

## Requirements
- **Joining:** at the character select screen (or in the hub), a second device pressing a
  button joins as a new player; each player picks a character. Leaving is possible in the hub.
  `GameMode` becomes co-op as soon as a second player joins.
- **Input per device:** a `PlayerSlot` / `InputDevice` component maps each player to one input
  device. Input systems write intents only for the player whose device produced the input. The
  mouse belongs to the keyboard player.
- **Gameplay checks:** find every place that still assumes one player (`single()` on players,
  one camera target, one inventory window, the first floor test helpers, "the" player in
  dialogue, shops, crafting, runes, chests, the run-over screen) and make it per player.
- **Rules from the design doc:** windows never freeze in co-op (**changed 29 Nov 2026, task 34:
  a window now stops the game for everyone in co-op too**, like the pause menu); anyone pausing
  pauses everyone;
  the run ends when the last player dies (dead players stay `Dead` until the next floor or
  stay down for the run: propose which); loot and gold: shared or per player (propose; the
  simplest fair rule: loot goes to whoever picks it up, gold is per player).
- **Windows:** each player's windows (inventory, shop, dialogue) open on their side of the
  screen and are driven by their own device; two windows can be open at once.
- **HUD:** one health bar, quick slots and ability bar per player, in the corners.
- **Saving:** run saves and the leaderboard store every player. Profiles: the run belongs to the
  profile that started it.
- **Online later:** don't add a networking crate. Note in your report anything that would make
  client-server harder later (local-only state in gameplay, input read directly by gameplay
  systems).
- **Tests:** a two-player version of `tests/first_floor.rs` (both players get through the hub
  and down the stairs).

## Done when
Two players (keyboard + controller) can play a run together from the hub to floor 2 with their
own HUDs and windows, the two-player test passes, and single-player works as before.
