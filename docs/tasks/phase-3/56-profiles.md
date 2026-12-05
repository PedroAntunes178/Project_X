# Task 56: Profiles: as many as you like, single-player and co-op

**Touches:**
- `src/core/profiles.rs` (profile IDs and kinds, no more fixed slots);
- `src/persistence/` (the profile requests, the folder layout, reading older saves);
- `src/ui/` (`menu.rs`: the profile menu; `lobby.rs`: joining only in co-op profiles;
  `widgets.rs`: the profile actions);
- small follow-ups where `Profiles` is read in tests (`src/chests/tests.rs`,
  `src/progression/past_life.rs`) and in `examples/ui_demo.rs` and
  `examples/persistence_demo.rs`;
- `tests/`;
- docs: none expected. The design docs already describe the result:
  - `docs/design/menus-and-saves.md` ("Profiles and saves");
  - `docs/design/progression.md` ("Past life", the co-op bullet);
  - `docs/design/coop.md` ("Joining").

**After:** 53 (the docs above). **Round:** later, when the owner picks it; it touches no
other task's files.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- the three design docs above, and `docs/design/online.md` ("Saves") for why a profile needs an
  ID;
- `src/core/profiles.rs`, `src/persistence/profile.rs` and `src/ui/menu.rs`.

## Goal
Profiles are 3 fixed slots today, and any profile can play alone or in co-op, so a co-op
party's joint past life can end up in a single-player run. Build what `menus-and-saves.md`
describes: as many profiles as the player likes, each either single-player or co-op for good.

## Today
- `PROFILE_SLOTS = 3`; `Profiles` is an array of slots, and every request names a slot index.
- Each slot is a folder `profile_1/` … `profile_3/` with `profile.ron` (name, stats),
  `settings.ron`, `past_life.ron` and `run.ron`. `profiles.ron` remembers the last slot.
- The main menu shows the three slots as cards (Select, Delete, or New profile).
- Character select lets anyone join with Start or J, whatever the profile.
- The past life of a co-op run (the joint pool) is saved to whichever profile is active.

## What to build
- **Profile IDs:** each profile gets a stable, random ID (`ProfileId`, 64 bits, shown as hex),
  made when the profile is made and saved in `profile.ron`. Online co-op will use it to hand
  characters back; nothing online is built here.
- **Kinds:** `ProfileKind::{Single, Coop}`, chosen when the profile is made, saved in
  `profile.ron`, never changed.
- **As many as you like:** `Profiles` holds a list of profiles; the requests name a `ProfileId`:
  create (name and kind; the new profile is selected), rename, delete, select.
  - New profiles go in `profile_<id>/` folders; at startup every `profile_*` folder with a
    `profile.ron` is loaded, so the old `profile_1/` … `profile_3/` folders keep their names.
  - `profile.ron` also keeps when the profile was last played (a run started, saved or ended),
    for the menu's order.
- **Older saves still load:**
  - `profile.ron` and `profiles.ron` get a new format version; the old versions are read and
    converted, not reported as unreadable.
  - An old profile gets a new ID. Its kind is co-op if its saved run has more than one player,
    single-player otherwise. Its "last played" is the newest file time in its folder.
  - The old `profiles.ron` (last slot) is turned into the last profile's ID.
- **The profile menu:**
  - Two lists, **Single-player** and **Co-op**, each with the most recently played first, and a
    "New single-player profile" / "New co-op profile" button.
  - Each profile shows its name, its numbers (runs, victories, best floor, time played) and a
    saved run, with Select, Rename and Delete. Deleting asks first, as today.
  - The lists scroll when they get long, and the controller and keyboard reach every button.
  - A new profile's name box starts empty; leaving it empty (always, with a controller) names it
    "Adventurer N", with the first N no other profile uses. Renaming uses the same box, filled
    with the current name.
- **Character select:**
  - **Single-player profile:** no joining; the join hint is gone.
  - **Co-op profile:** Start / J join as today. The run can't start alone: "Begin" waits, and
    the bar says it is waiting for a second player.
  - **No profile selected** (nothing is saved): as today, alone or with others.
- **Past life:** the joint past life of a run with more than one player is saved only to a
  co-op profile. If a single-player profile somehow ends a run with several players, its past
  life is left as it was and a warning is logged.
- **Tests:**
  - persistence: create, rename, delete and select by ID survive a restart; many profiles; an
    old 3-slot save folder (old `profile.ron`, `profiles.ron`, a co-op `run.ron`) loads with the
    right kinds and the last profile selected; the past-life rule above;
  - UI: the menu lists the two kinds apart, newest first; the default name; joining is refused
    in a single-player profile, and a co-op profile doesn't start alone.

## Owner checkpoints
A build to try with `PROJECT_X_SAVE_DIR=/tmp/px-profiles`, before committing: make, rename and
delete profiles of both kinds with the mouse, keyboard and controller, and check character
select for each kind. To try the old-save conversion, copy the owner's save folder there first.

## Done when
- The owner has tried it.
- Older saves load as described.
- `cargo build`, `cargo clippy --all-targets` (no warnings) and `cargo test` (with
  `first_floor` and `coop_first_floor`) pass, and `ui_demo` and `persistence_demo` still run.
