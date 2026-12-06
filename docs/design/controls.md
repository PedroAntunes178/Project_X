# Controls

How players move and act: with a mouse and keyboard, or with a controller. Mouse, keyboard and
controller work side by side; the last one used wins. Key hints (HUD slots, the selection hint)
show the controller's buttons while it is in use.

**Code:** `src/player/` (input, movement, reach), `src/ui/` (selection, hover, hints, settings),
`src/core/settings.rs` (bindings).

## Mouse and keyboard
- **Click-to-move**, with the move button chosen in settings (left or right):
  - click the ground to walk there along a path;
  - click a monster to select it, walk up and attack it;
  - click something you can use (a chest, NPC, station, door, stairs, loot or plant) to select it,
    walk there and use it.
- **Easy to click:** a click near a monster or thing counts as clicking it. Each one is a short
  line on screen from its feet to about head height, and the nearest one within a radius around
  the cursor (about 4.5% of the picture's height) is picked. Monsters win over things a little
  (their distance counts as 70%), and whatever the cursor is right on always wins. Only when
  nothing is near does the click land on the ground. This works the same in every part of a
  split screen.
- **The outline:** whatever a click would pick is outlined before you click: a bright line with a
  dark rim, red on monsters and gold on things, so it reads on every biome.
- **The other button** (right if you move with left) does what settings say:
  - **Walk only** (the default): walk to the ground under the cursor, looking through monsters
    and things, to slip past monsters or walk right up to one without attacking it. The
    selection stays. Holding the button keeps walking towards the cursor until you let go.
  - **Select:** select without moving or acting.
  - **Attack here:** stand still and attack once towards the click (at a monster near the
    cursor, at it).
- **Clicks go through the HUD:** only buttons catch the mouse. The skill bar, the health
  panel and the minimap let clicks (and the outline) through to the world below them.
- **You must be able to get there:** a short walk must lead to the thing, so there's no opening
  chests through walls or from the foot of a cliff. Walks stop beside chests, stations and NPCs
  instead of inside them.
- **Names and markers:** pointing at something you can click shows its name next to the
  outline. Items on the ground
  show their own model or a loot bag, with a small marker floating above.
- **Selecting:**
  - The move button selects what it clicks, as above, so Space and the spells follow it.
  - A ring shows under the selection (red on monsters, gold on things), and a hint says what
    Space will do.
  - Click empty ground with the move button or press Esc to clear it; Esc then doesn't pause.
  - Each player has their own selection. It clears when the target dies or disappears, or the
    floor changes. A monster you fight back becomes your selection
    ([combat.md](combat.md#attacking)).
- **Space, the quick action:**
  - with a selected monster, walk up and attack it;
  - with anything else selected, walk there and use it;
  - with nothing selected, use the nearest thing in reach: loot or a plant at your feet, a chest
    next to you, an NPC. With nothing near, nothing happens.

  Space never walks across the map without a selection.
- **Spells and throws:** they aim at the selected monster when there is one (Q/W/E/D cast at it,
  F throws at it right away). Otherwise they aim at the cursor (F enters throw mode, then you
  click).
- **Default keys** (all rebindable):

  | Key | Action |
  |---|---|
  | Q, W | weapon active spells |
  | E, D | armor active spells |
  | F | throw (at the selected monster, else click a target) |
  | 1–4 | potion and food quick slots |
  | Space | the quick action: use or attack the selection, or the nearest thing |
  | Shift | dash or roll towards the cursor ([combat.md](combat.md#dash-or-roll)) |
  | M | map |
  | other mouse button | walk only, select or attack here (right if you move with left) |
  | I | inventory and character window |
  | Esc | close the open window, else clear the selection, else pause |
  | F9 | bug report |

## Controller
The whole game plays without a mouse.
- **The left stick walks directly** (no click-to-move). Every tick, the character heads for a
  floor point one or two steps away in the stick's direction (relative to the screen), along the
  floor graph, so it never walks off an edge or through a wall. Releasing the stick stops. The
  camera looks a little ahead of where you walk.
- **Targeting** uses the selection:
  - LT cycles through nearby monsters and things: what's in front first, and only what you can
    see.
  - Flicking the right stick selects what lies that way.
  - Clicking the right stick clears the selection; so does B, if B isn't the dodge button.
  - Spells and throws aim at the selected monster. Without one, they aim at the nearest monster
    in front (aim assist), else straight ahead.
  - A with nothing selected and nothing in reach selects and attacks the nearest monster.
- **Default layout** (in-run buttons are rebindable in Settings):

  | Button | Action |
  |---|---|
  | A | the quick action on the selection or the nearest thing; else attack the nearest monster |
  | X, Y | weapon active spells |
  | LB, RB | armor active spells |
  | RT | throw a quick-slot potion at the selection or the nearest monster |
  | LT | next target |
  | right stick (flick) | select what lies that way |
  | B | dash or roll (along the left stick); in menus and windows: back or close |
  | right stick (click) | clear the selection |
  | D-pad up, right, down, left | quick slots 1–4 |
  | Start | pause (in menus: back or close) |
  | Select | map; hold for half a second: inventory |

- **Menus and windows** (every one, including the shop, crafting, the rune desk and dialogue):
  - the D-pad or left stick moves the highlight to the nearest button that way;
  - A presses it, and B goes back or closes;
  - long lists scroll to the highlight.

  The controller can't type: a profile created with it gets the default name ("Adventurer 2"),
  and the bug report needs a keyboard.
- **Settings** have a Controller section:
  - rebinding: Start cancels, and Start, A in menus and B are fixed so nobody locks themselves
    out;
  - the stick dead zone;
  - vibration on or off. Rumble comes when you get hit; Bevy can't rumble controllers on macOS,
    so it does nothing there.
- **Unplugging** the controller in use pauses a single-player run.

## Pause and windows
- **Pause:** any time. Game time stops, and so does the leaderboard timer. The background is
  blurred, with a dark overlay as the fallback. In co-op, any player pausing pauses everyone, and
  everyone sees the pause screen.
- **Windows freeze the game** (inventory, crafting, inscribing, shop, dialogue, full map). Time
  and the leaderboard timer stop while one is open, for every player. Who drives a window in
  co-op is in [coop.md](coop.md#windows).
- **Station windows** (cauldron, campfire, rune desk, rune stone) can't be opened with a hostile
  nearby. The inventory works anywhere.
