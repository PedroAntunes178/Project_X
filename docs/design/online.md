# Online co-op

Online co-op is [couch co-op](coop.md) over a network: the same party of up to four, the same
floors, rules and camera. This doc covers only what the network changes.

**Code:** `src/net/` (connecting, what travels), `src/player/` (intents), `src/persistence/`.

## Host and guests
- **The host** is one player's game. It runs the world: monsters and their AI, combat, loot,
  chests, doors, the stairs, and the run save. Its own players play with no delay.
- **Guests** join the host's game. Each guest's game builds the floors itself from the seed,
  draws the world, moves its own characters and sends what its players do.
- **No dedicated server:** the host plays too, and the session lasts as long as the host stays.
- **At most four players** in all, as on one screen, however many machines they play on.
- **Couch and online mix:** a machine can bring more than one player, each with their own device
  (two on a sofa and two friends online, say). Each machine splits its
  own screen among its own players, as on one screen ([coop.md](coop.md#camera)); a machine with
  one player shows only that player.

## Connecting
- **By code,** the usual way: the host's lobby shows a short code (`KX7-4PM`), and guests type
  it in.
  - A small server of our own hands out the codes and introduces the machines, so they can
    connect directly even behind home routers (a *rendezvous*).
  - When a direct connection fails, the same server passes the traffic along (a *relay*).
  - The game finds the server by a domain name, never a fixed address, so the server can move
    without breaking builds already handed out.
- **By address,** the fallback: the host's lobby also shows its address and port, and a guest can
  type them in under "Join by address". It works on a home network with no internet, for testing,
  and when the server is down; over the internet the host must forward the port on their
  router.
- **The lobby** is character select ([coop.md](coop.md#joining)): guests arrive there, and each
  machine's players join, pick and ready up like couch players. Player slots go in the order
  players joined, whichever machine they are on. Nobody joins a run already under way, except to rejoin it
  ([Leaving](#leaving)).

The choices for codes, and why it is our own server:

| | Address only | Our own server | Steam | Epic Online Services |
|---|---|---|---|---|
| **Works for** | home networks, or hosts who can forward a port | everyone | Steam copies only | everyone; no Epic account needed |
| **Cost** | none | a small rented server and its relay traffic | the Steam store fee | none |
| **Upkeep** | none | we run and update it | Valve runs it | Epic runs it |
| **Invites** | none | codes | Steam friends and invites | codes, or friends with Epic accounts |
| **In Rust** | plain UDP | plain UDP, plus a small server program | a maintained crate | C SDK, thin Rust bindings |

Our own server works for everyone on every system, with no store account, and a home server
can run it: a relayed session needs about 30 KB/s. A code only leads to an address, so joining by
address comes almost free with it.

## What travels
Floors are never sent: every machine builds the same floor from the seed and the packs
([modding.md](modding.md#seeds-and-the-leaderboard)). What travels is who does what, and what
the host decided. Sizes are rough, for four players and a busy fight.

| What | Direction | When | Size |
|---|---|---|---|
| **Join:** game version, packs, profile name, how many players | guest → host | once | < 1 KB |
| **Welcome:** seed, run state (depth, floor memory, potion knowledge), every player's character and things | host → guest | on joining and on each new floor | 5–20 KB |
| **A player's movement:** position, facing, moving or dodging | each machine → the others, through the host | up to 20 times a second while it changes | ~16 B |
| **Actions:** attack or cast at a target, interact, pick up, use, equip, move an item, buy, sell, craft, inscribe | guest → host | when they happen | 8–40 B |
| **Monsters near any player:** position, facing, what they're doing | host → guests | 20 times a second | ~12 B each, ~400 B per update |
| **Facts:** damage dealt, deaths, downs, spawns, drops, items gained or lost, chests and doors opened, statuses, stairs taken | host → guests | when they happen | 10–50 B each |

That is about 10 KB/s down and 1 KB/s up for a guest, and 30 KB/s up for a host with three
guests: any home connection, and cheap to relay.

- **Naming things:** what a floor is built with (its monsters, chests, doors, gatherables,
  people) has the same number on every machine, from the order the floor builds it. What appears
  later (minions, drops, summons) gets its number from the host.
- **Never sent:** floor layouts, animation, cosmetic randomness, the camera, the UI and sounds.
  Each machine makes them from the facts.

## Who decides
| What | Decided by |
|---|---|
| A player's own movement, dodges and rolls | that player's machine |
| Monsters: spawning, AI, movement, attacks | the host |
| Hits, damage, healing, status effects, downs, deaths | the host |
| Loot, picking up, chests, keys, doors, gatherables | the host |
| Inventory, equipment, gold, crafting, inscribing, buying, selling | the host, when the guest asks |
| Skill XP and levels | the host |
| Taking the stairs, the end of the run | the host |

- **Friends, not strangers:** the host trusts its guests. It only checks that a guest's moves are
  possible (walkable, and no faster than the character), to catch bugs rather than cheats.
- **Every roll is the host's:** crits, loot, crafting results, blind inscriptions, monster AI.
  Guests show the results.
- **Two players, one thing:** when two players grab the same item or open the same chest, the
  host takes whichever request reached it first.

## When a message is late
- **Your own actions show at once:** a guest's swing, cast or dodge plays straight away. The hit,
  the damage number and the health bars follow when the host confirms, one round trip later.
- **Others are shown a little in the past** (about 0.1 s), smoothed between updates, so they move
  evenly. When updates stop, they stand still.
- **Guesses are corrected:** a guest's inventory shows a change at once and puts it back if the
  host refuses it (someone else got the item first).
- **Monster hits** on a guest are decided by the host, against the guest's latest position and
  dodge. Monster attacks wind up for longer than a round trip, so a guest who reacts to the
  wind-up can still dodge.
- **Silence:** after 3 s without messages, a banner says the connection is slow; after 20 s the
  player counts as having left.

## Pause and windows
On one screen, a window or the pause menu freezes the game for everyone
([controls.md](controls.md#pause-and-windows)). Online, nothing freezes:
- **Windows** (inventory, shop, crafting, map...) open over a running game. Your character stands
  still and can still be hit. Each machine shows one window at a time, owned as on one screen
  ([coop.md](coop.md#windows)).
- **The pause menu** opens over a running game too, and so does the F9 bug report box.
- **The leaderboard timer** keeps running, so online runs are timed without pauses.
- **Station windows** still need no hostile nearby to open. One that comes close doesn't close
  them.
- **An unplugged controller** doesn't pause either: that player stands still until a device
  takes them over.

## Saves
- **The host keeps the run:** the run save is in the host's profile and holds every player's
  character and things, as in couch co-op ([coop.md](coop.md#floors-loot-and-leaving)). Only the
  host can continue it.
- **Co-op profiles:** every machine plays an online run with one of its co-op profiles
  ([menus-and-saves.md](menus-and-saves.md#profiles-and-saves)).
- **Continuing online:** the host continues the run and opens the lobby. Each guest machine gets
  its own characters back: a profile has an ID, and the save remembers which profile's machine
  played which characters. A character whose player doesn't come stays out of the run.
- **The run's past life is the host's:** the chance of Past Knowledge Orbs in chests, and what an
  orb gives back, come from the host's profile.
- **Guests take home** their profile's numbers (runs, victories, best depth, play time) and the
  run's leaderboard entry with the whole party.
- **Every machine's co-op profile records the joint past life** of the party
  ([progression.md](progression.md#past-life)).

## Leaving
- **A guest leaves** (through the pause menu, or the connection is lost), with every player on
  their machine:
  - their characters disappear from the world, carrying their things;
  - the host keeps the characters in the run, and saves them, so the guest can rejoin with the
    same code or address and appear next to Player 1;
  - the run goes on with whoever is left, and ends when every player still there is down.
- **The host leaves:** the session ends for everyone. Guests return to the main menu with a
  message. The run stays in the host's save, at the start of the last floor anyone entered.
- **No host change:** a guest never takes over as host.

### Versions and packs
A guest must have exactly the host's game version and the same packs, in the same versions and
order ([modding.md](modding.md#versions-and-saves)). Otherwise the join is refused, and the
message says what differs.

## What the code keeps ready
Online co-op relies on rules every module already follows (`CLAUDE.md`):
- **Input becomes intents,** and gameplay reads only intents. A guest's intents then arrive over
  the network instead of from a device.
- **Every player is looped over** with `With<Player>`; nothing assumes one player or one screen.
- **Floors depend only on the seed** (and the packs), never on what players did.
- **Gameplay randomness** comes from `RunRng`, per floor and label, so the host's rolls never
  depend on what guests' machines drew. Cosmetic randomness never touches it.
- **One writer per fact:** combat alone deals damage and decides deaths, so only the host's
  combat runs.
- **Modules talk through messages,** which are the facts the host sends.
- **Discontinuous moves send `Teleported`,** so a guest snaps instead of sliding.

What today's code does that online must change:
- **Rolls in draw order:** combat (crits, aim spread), runes, crafting, throwing and monsters (AI
  and their drops) each draw from one stream that lasts the floor or the run, so a result depends
  on everything rolled before it. Two machines rolling would soon disagree, so **guests never
  roll**: the host does all of it.
- **Things named by `Entity`:** every intent and fact names its player, target or item holder by
  `Entity`, which differs on every machine. Players have `PlayerSlot`, and what a floor builds has
  `SpawnIndex`; minions, drops, projectiles and thrown potions have no lasting number yet.
- **Pausing is per machine:** any window or the pause menu stops that machine's game time.
  Online play needs a mode where neither does, and an unplugged controller doesn't pause the run.
- **Each machine rolls a seed** when it reaches character select. Guests take the host's.
- **The run's state is local:** floor memory (opened doors, gathered plants), known spells and
  potion knowledge live on each machine. Guests take the host's copy and its updates.
- **Devices are local:** a player is driven by the keyboard and mouse or a controller; there is
  no remote player yet, and single-player or co-op is worked out from the local party, so a
  machine with one local player in an online run would think it plays alone.
- **Saves don't know profiles:** a run save lists the players by slot, without whose profile
  played each.
