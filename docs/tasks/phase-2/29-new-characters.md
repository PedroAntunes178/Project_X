# Task 29: New characters and races

**Touches:** `src/content/races.rs`, `src/content/characters.rs`, `src/content/appearances.rs`,
`src/core/races.rs` (stats, talent, body type), `src/progression/` (the talent multiplier),
`assets/models/kaykit/` (converted models), `src/ui/` (character choice), `src/core/monsters.rs`
only if character definitions need a new field, `src/persistence/` (the
chosen character in run saves and the leaderboard, if not already stored),
`docs/design/game-design.md` ("Player and controls", "Art").
**Round:** 3, after tasks 28 and 37 (uses their conversion script; if task 37's clips were
approved, convert the new characters with the skeleton kept and give each a clip set). Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md`, `docs/design/rigs.md` and task 28's report first.

## Goal
Three new playable characters from KayKit, each with its own race: the **Avian Swordsman**, the
**Tiefling** and the **Orc Raider**, next to the Wanderer.

## Decided
- **Races differ in stats:** each race has its own **starting stats** and an **inherent
  talent**: one or two stats gain XP slightly faster. Keep the differences small so no race is
  the "right" choice. Put them in content (`RaceDef`) and the multiplier rule in `progression`
  (where stat XP is granted).
- **The numbers** (proposed at the owner's request; tune them after playing). Every race starts
  with the same total (50, like today's Wanderer with 10 in each stat) and the same total talent
  bonus (+30% spread over its stats), so races differ in shape, not in power:

  | Race (character) | Str | Tou | Agi | Dex | Mag | Talent (XP gain) | Feel |
  |---|---|---|---|---|---|---|---|
  | Human (Wanderer) | 10 | 10 | 10 | 10 | 10 | every stat ×1.06 | the all-rounder: no weak spot, grows evenly |
  | Avian (Avian Swordsman) | 8 | 6 | 16 | 12 | 8 | Agility ×1.15, Dexterity ×1.15 | fast and precise, fragile; dashes |
  | Tiefling | 8 | 8 | 10 | 8 | 16 | Magic ×1.15, Dexterity ×1.15 | the natural caster, good with thrown potions |
  | Orc (Orc Raider) | 16 | 14 | 6 | 7 | 7 | Strength ×1.15, Toughness ×1.15 | hits hard, takes hits, carries more, slow |

  Check in play: the move-speed gap between the avian (Agility 16) and the orc (6) should be
  noticeable but small; the orc's low Agility must not lock it out of early items with Agility
  requirements (e.g. the one asking for 15) for long. Stats go to 999, so a few points at the
  start fade as the run goes on; the talents are what keeps each race's character.
- **Armor looks per body type, not per race:** `AppearanceDef` is keyed by a body type that
  several races share (`RaceDef::body`). Every character body has similar dimensions (all
  KayKit `Rig_Medium`), so one look should fit all four. The owner may revisit it if something
  looks weird, so keep the change small and easy to split again.
- **Choosing:** the game already has a character select screen (`AppState::CharacterSelect`,
  `ui/menu.rs`) with only the Wanderer. Keep it and show each character's turning model, race,
  starting stats, talent and a short description.
- **Dash or roll** per race is task 36 (avian dash, orc heavy roll, human and tiefling roll);
  leave room for it in `RaceDef`.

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
- A `RaceDef` per race (rig, body type, starting stats, talent) and a `CharacterDef` per
  character (model, starting items, motion profile). The Wanderer's human race gets stats and a
  talent too.
- Move the existing armor and backpack looks from race to body type, and check every armor on
  all four characters in `model_viewer`.
- Tests: starting stats per race, the talent multiplier, looks found by body type.
- The chosen character is stored in the run save and shown on the leaderboard.
- `model_viewer` shows all four; the procedural animation moves each well (tune motion profiles:
  the avian could be snappier, the orc heavier).

## Done when
A new run can start as any of the four characters, each looks right without armor and with the
armor in the game, and saves and the leaderboard remember who was played.
