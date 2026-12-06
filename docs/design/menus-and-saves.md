# Menus and saves

**Code:** `src/ui/` (menus, credits, leaderboard), `src/persistence/`, `src/core/profiles.rs`.

## Menus
- **The main menu** is simple, Hades-like.
- **Credits:** a Credits button opens a slowly scrolling list.
  - The mouse wheel, the arrow keys, Page Up and Page Down, the sticks or the D-pad scroll by
    hand.
  - Esc, Back or B returns.
  - Every KayKit pack the game uses is credited.
- **Font:** all text uses the full Fira Mono Medium (`assets/fonts/`, OFL), so names can use
  letters like ī and ņ.

## Profiles and saves
- **Profiles:** as many as you like. Each has its own name, past life, stats and settings, plus
  one resumable run.
- **Two kinds,** chosen when a profile is made and never changed:
  - a **single-player profile** plays alone;
  - a **co-op profile** plays with others, on one screen or online ([coop.md](coop.md),
    [online.md](online.md)). Its character select waits for a second player.

  A co-op party's joint past life stays in co-op profiles and never reaches a single-player run.
- **The profile menu** lists single-player and co-op profiles apart, the most recently played
  first. It makes, renames and deletes profiles; deleting asks first.
- **Saving** happens only on floor entry. A save holds the seed, the depth, the player state, the
  floor memory and potion knowledge. Floors are rebuilt from the seed.
- **Where:** saves live in the system's usual folder for app data. An update must still read the
  saves of older versions.
- **The past-life record** is saved per profile ([progression.md](progression.md#past-life)).

## Leaderboard
A local leaderboard keeps:
- the deepest floor and the time, without pauses;
- the seed, the character, the weapon and the cause of death.

It sorts by depth, then time, and victories rank highest.
