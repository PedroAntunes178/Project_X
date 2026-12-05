# Co-op

Two to four players play together on one machine (couch co-op), each with their own device.
Online co-op works the same way over a network.

**Code:** `src/player/devices.rs`, `src/camera/`, `src/ui/` (HUD, lobby, window owners),
`src/persistence/`.

## Joining
- **At character select,** a controller joins with Start and the keyboard with J.
- **Picking:** each player moves their own cursor (left/right) and picks a character; any of
  them, the same one too.
- **Readying:** A or Enter readies. B or Esc un-readies, and pressed again, leaves. The run starts
  when everyone is ready.
- **Player 1** is whoever was there first.
- **Alone,** the screen works as in single-player.

## One device per player
- **Devices:** the keyboard and mouse are one player; each controller is another.
- **Slots:** every player has a slot (Player 1–4) with a colour.
- **Rumble** goes only to the player who was hit.
- **Unplugging:** an unplugged controller pauses the run. The next free device that presses a
  button takes that player over; this is also how a continued co-op run hands out devices.

## Camera
- **Shared while close:** one view follows the middle of the players still standing. It zooms
  out a little, up to 20% further than the scroll-wheel zoom, to keep everyone on screen.
- **Split when apart:** past that, the screen splits, but only between the players (or groups of
  players) that no longer fit together.
  - Every player is shown at a scaled-down copy of where they stand around the centre, and each
    part of the screen shows the camera of the nearest player (a "Voronoi" split).
  - Two players: a line through the centre, perpendicular to the line between them, turning as
    they move.
  - Three players in a triangle: three wedges meeting in the middle. In a row: strips.
  - Players standing together share one picture with no line between them; for example, three
    players with two of them together get two parts.
- **No jumps:** splitting starts with every part showing the same picture, then the dark lines
  fade in as the players part. Merging works the same way, backwards.
- **Downed players don't count.** The mouse clicks through whichever part of the screen it is
  over. Teleports and new floors snap the cameras.

## HUD
- **One shared mini-map** (top right) zooms out to show every player.
- **Player panels:** all the players' panels sit along the bottom.
  - The width is shared out in equal columns in player order, Player 1 leftmost.
  - Each panel is centred in its column and shrunk if it doesn't fit, so panels never overlap.
  - A panel shows the player's name, health, gold, and spells over quick slots, with that player's
    key or button labels and selection hint.

## Windows
Windows freeze the game for everyone ([controls.md](controls.md#pause-and-windows)).
- **Where:** a window opens in the middle of the screen, with a banner at the top naming whose it
  is ("P2 · Orc Raider · Shop").
- **Whose:** a window belongs to the player who opened it, through the interaction that opened
  it. Only the owner's device (keys, mouse or controller) drives and closes it; the other players'
  input does nothing meanwhile.
- **One at a time:** only one window is on screen at once.

## Falling
- **Down, not dead:** a player at 0 health is *down* until the next floor. They lie where they
  fell and can't act.
- **Getting up:** when the others go down the stairs, they get back up at the stairs with half
  their health.
- **The end:** the run ends only when every player is down at once.

## Floors, loot and leaving
- **Floors** are the same for any number of players.
- **Loot:** whoever picks something up gets it. Gold, the greeter's kit and the Tower Key are
  per player.
- **Trading:** items change hands only by selling and buying at a merchant; there is no direct
  trade.
- **Saves** keep every player's character and things, and the leaderboard lists the whole party.
- **Leaving:** on the tutorial island, the pause menu lets any player but Player 1 leave. With one
  player left the game is single-player again, and every device drives that player.

## Online co-op
- **Host-client:** one player's game hosts and runs the world. The others join with a code, send
  their intents and get the changes back.
- **Only changes travel:** every machine builds each floor itself from the seed.
- **Who decides:** each machine moves its own character, and the host decides everything shared:
  damage, deaths, loot, chests and doors.
- **Connecting** players over the internet needs a small outside server (codes, relaying) or a
  platform service.
- **Still open:** how windows and saves work online.
