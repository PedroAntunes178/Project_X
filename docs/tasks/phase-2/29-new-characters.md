# Task 29: New characters and races

**Touches:** `src/content/races.rs`, `src/content/characters.rs`, `src/content/appearances.rs`,
`assets/models/kaykit/` (converted models), `src/ui/` (character choice), `src/core/races.rs`
and `src/core/monsters.rs` only if the definitions need a new field, `src/persistence/` (the
chosen character in run saves and the leaderboard, if not already stored),
`docs/design/game-design.md` ("Player and controls", "Art").
**Round:** 3, after task 28 (uses its conversion script). Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md`, `docs/design/rigs.md` and task 28's report first.

## Goal
Three new playable characters from KayKit, each with its own race: the **Avian Swordsman**, the
**Tiefling** and the **Orc Raider**, next to the Wanderer.

## Open questions (ask the owner before starting)
- **Races:** only a different look, or small racial traits too (e.g. a stat leaning, a starting
  item, one racial ability)? The design doc so far has one character; any trait must stay small
  so no race is the "right" choice.
- **Choosing:** the game already has a character select screen (`AppState::CharacterSelect`,
  `ui/menu.rs`) with only the Wanderer. Recommended: keep it and show each character's turning
  model, race and a short description.
- **Armor on four races:** every armor needs one look per race (`AppearanceDef`). KayKit
  characters share the same skeleton proportions (`Rig_Medium`), so one look may fit several
  races. Consider keying looks by **body type** instead of race (a `RaceDef::body` that several
  races share), so new races don't multiply the armor work. Propose it; it touches `core` and
  `content/appearances.rs`.

## Assets
In `/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`:
- `KayKit Mystery Monthly Series 6 (1.1)/9 - March 2026 - Avian Swordsman/characters/AvianSwordsman.glb`
- `KayKit Mystery Monthly Series 5 (1.1)/12 - June 2025 - Tiefling/characters/Tiefling.glb`
- `KayKit Mystery Monthly Series 4 (1.1)/1 - July 2023 - Orc Raider/character/`

## Requirements
- Convert each with `tools/blender/kaykit_to_rig.py` (task 28). Like the Wanderer, they start
  **without armor**: remove helmets, plates and pads, keep clothes and what belongs to the body
  (horns, tail, wings, feathers). Extra body parts animate: `Tail` is in the `Biped` template;
  propose names for wings or similar if needed. Check the results with the owner.
- A `RaceDef` per race (rig, body type) and a `CharacterDef` per character (model, starting
  stats/items, motion profile).
- Armor looks for the new races, or the body-type change above.
- The chosen character is stored in the run save and shown on the leaderboard.
- `model_viewer` shows all four; the procedural animation moves each well (tune motion profiles:
  the avian could be snappier, the orc heavier).

## Done when
A new run can start as any of the four characters, each looks right without armor and with the
armor in the game, and saves and the leaderboard remember who was played.
