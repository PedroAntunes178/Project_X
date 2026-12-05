# Modding and DLC

All of the game's content comes in **packs**: the base game is one, a DLC is another, and a mod
is one a player installs. A pack adds items, monsters, biomes, spells, characters and the rest,
written as data files, plus the models and sounds they use.

**Code:** `src/core/registry.rs` and `src/core/ids.rs` (registries and IDs),
`src/core/validation.rs`, `src/content/`, `src/persistence/` (saves).

## Packs
- **The base game** is the pack `base`. It is written in the same data files as any other pack,
  so whatever the base game can do, a pack can do too.
- **A DLC** is a pack made with the game and shipped inside it. It may bring new behaviours (see
  below), because those are built into the game.
- **A mod** is a pack anyone can make. It is data and assets only.
- **What's in a pack:** one folder, named after the pack:
  - `pack.ron`, the manifest: the pack's ID, name, author, description, its version, the game
    versions it is made for, and the packs it needs (with their lowest version);
  - content files (`.ron`), one per kind of content (`items.ron`, `monsters.ron`,
    `biomes.ron`...), in the same shapes as the base game's;
  - its assets: models, textures, sounds, arena maps.

## Data and code
- **Data:** every number, name, description, requirement, drop list, habitat, spawn weight,
  palette, model and sound of a definition is in the pack's files.
- **Code:** what makes a thing *unique* is in the game's code, under a name: a monster's AI
  (`"melee_chaser"`, `"stone_warden"`), a spell's effect (`"frost_nova"`), a passive's rule. A
  definition picks its behaviour by that name.
- **A mod reuses behaviours:** it can make a new monster that fights like the Rat King or a new
  staff spell that works like Frost Nova with other numbers, looks and sounds. A new kind of
  behaviour needs the game (or a DLC) to add it.

## IDs
- **Namespaced:** every content ID is `pack:name`, e.g. `base:sword` or `frost:ice_wand`.
  - Inside a pack's own files a bare name means that pack: `sword` in the base game's files is
    `base:sword`.
  - Naming another pack's content needs its prefix, and that pack must be among those it needs.
- **Pack IDs** are lowercase letters, digits and `_`. `base` is reserved, and two installed packs
  with the same ID are refused.
- **No clashes:** two packs can both have a `sword`; they are different things. Within one pack,
  a duplicate ID is an error.
- **Saves from before namespaces** read a bare ID as `base:`.

## Load order
- **Order:** `base` first, then DLC, then mods. Mods load after the packs they need; the rest
  follow the order the player sets in the Mods menu.
- **Adding:** a pack's new content joins the base game's: new monsters join spawn tables by their
  habitats, new items join loot by their drops and tiers, new biomes join the tower's rolls.
- **Replacing:** a pack may replace another pack's definition by giving the full definition again
  under the same ID, in its `replaces` file. When two packs replace the same thing, the later one
  wins, and the Mods menu says so.
- **Checking:** every pack is checked when the game starts, the same way as the base game: IDs
  that point at nothing, unknown behaviour names, missing assets, broken rune slot rules. A pack
  with errors is turned off, and the Mods menu shows why. The game never crashes on a bad pack.

## Assets
- **Paths** in a pack's files are relative to that pack's folder (`models/ice_wand.glb`). Another
  pack's asset is named with its prefix (`base:models/sword.glb`).
- **Formats:** the same as the base game's: glTF (`.glb`) models with the rig names from
  [art.md](art.md), `.ogg` sounds, `.png` textures, and arena maps in the arena text format.
- **Missing assets** fall back to the definition's placeholder shape and colour, or silence, and
  are listed by the check.

## Seeds and the leaderboard
- **A tower depends on its packs:** the same seed with different packs gives a different tower,
  since the packs change what can be rolled. A seed is replayed with the same packs in the same
  order.
- **Runs record their packs:** every run save and leaderboard entry keeps the list of packs (ID
  and version) it was played with.
- **Modded runs** are marked on the leaderboard. Runs with only `base` and DLC are not.

## Versions and saves
- **Pack versions** are `major.minor.patch`. A pack's author bumps the major version when an
  update removes or renames content.
- **Game versions:** each pack's manifest says which game versions it is made for. A pack made
  for an older data format is turned off with a message until it is updated.
- **Continuing a run** needs its packs:
  - **a pack is missing or turned off:** the run can't be continued, and the menu names the
    pack. The save stays until the pack is back or the player abandons the run;
  - **a pack has a newer version:** the run continues. Whatever no longer exists is removed: items
    from the inventory and equipment, spells from inscriptions, status effects. A message lists
    what was removed. A character that no longer exists can't continue.
- **Profiles, the past life and the leaderboard** always load. An ID they hold from a missing
  pack is kept as it is and shown by its raw name; a past-life skill that no longer exists gives
  no orbs.
- **Online,** every machine must have the same packs, in the same versions and order
  ([online.md](online.md#versions-and-packs)).

## Installing
- **DLC** comes with the game build and is turned on by default.
- **Mods** go in the `mods` folder of the game's data folder (next to the saves,
  [menus-and-saves.md](menus-and-saves.md#profiles-and-saves)): one folder or one `.zip` per pack.
- **The Mods menu** (from the main menu) lists every pack with its version, author and any
  problems. It turns packs on and off and sets the order. Changes take effect when it closes,
  back at the main menu; a run never changes packs midway.
