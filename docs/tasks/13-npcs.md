# Task 13: NPCs & dialogue

**Owns:** `src/npcs/`, `examples/npcs_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Tower structure") first.

## Goal
Talkable NPCs, starting with the floor-0 greeter who frames the whole run.

## Requirements
- A small dialogue system: dialogue trees as data in this module (lines, choices, actions),
  a dialogue box UI (this module owns it), opened by `InteractIntent` on an NPC.
- Spawn NPCs from `SpawnKind::Npc(name)` on `FloorGenerated` (`Faction::Neutral`, `Model`,
  `Interactable`).
- **Greeter (floor 0):** greets the player and offers:
  - **Tutorial:** steps (gather, brew, inscribe, fight a critter...). The tutorial itself can be a
    simple checklist driven by messages; finishing gives the chosen weapon and the Tower Key.
  - **Preset kit:** choose Sword or Staff; receive the weapon, starter items and the Tower Key.
  Either way set `RunState.weapon`.
- **Tavern keeper** (boss hints from the `TowerPlan`, e.g. "something waits around the tenth
  floor"), **healer** (heal for gold), **rune teacher** (calls the runes task's safe-reading API):
  dialogue + actions. Food/drink selling goes through the merchants task's shop.
- **Demo:** floor-0 mock with the greeter and other NPCs.

## Windows
- The dialogue box gets `ModalWindow` (freezes single-player, not co-op).

## Module APIs (round 3)
Messages, components and system sets that belong to one module now live in that module's
`api.rs`; `core` keeps the shared vocabulary. Read "Module APIs" in `CLAUDE.md` and put what
other modules need from yours in your own `api.rs`. `tests/module_boundaries.rs` checks that you
reach other modules only through `crate::<module>::api`.
- "Trade" sends `merchants::api::OpenShopRequested { customer, shop: npc::MERCHANT }` (or
  `npc::TAVERN_KEEPER`); the merchants task (14, in parallel) opens the shop window.
- The rune teacher sends `runes::api::{SafeReadRequested, RemoveCurseRequested}` (with the fee
  from `runes::api::{safe_reading_fee, curse_removal_fee}`).
- The chests module already checks the Tower Key on the floor-0 stairs: giving the key is enough.

## Done when
Both greeter paths end with a weapon and the Tower Key; other NPCs talk and perform their actions.
