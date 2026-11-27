# Task 10: Runes, abilities & inscription

**Owns:** `src/runes/`, `src/content/abilities.rs`, runes section of `src/content/items.rs`,
`examples/runes_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Abilities, runes and
inscription", "Stats") first. Study `core/abilities.rs` and `core/stats.rs`.

## Goal
Runes teach abilities; abilities work only when inscribed into equipment with Rune Ink.

## Requirements
- **Content:** M1 abilities (1–2 per weapon family, 1 armor passive, at least 1 curse) and a rune
  item per non-curse ability. Placeholders exist: replace or extend them.
- **Knowledge:** `RunState::known_abilities`. Write/handle `AbilityLearned`.
  Items show `UNREAD_RUNE_NAME` (+ tier and what it fits) until their ability is known.
- **Reading** (use a rune): mishap chance from progression's formula (Rune Reading vs tier).
  Mishaps: backfire damage, a negative status, or the rune shatters. Success: the ability is
  learned; the rune is **not** consumed. Expose a safe-reading function/message for the rune
  teacher NPC (task 13), who charges a fee.
- **Stations:** spawn `SpawnKind::Station { kind: RuneDesk, quality }` entities (`Station`,
  `Model(content::stations::station_model(kind, quality))`, `Interactable`). Field quality = "ancient rune stone": `FIELD_EXTRA_INK` more ink,
  `FIELD_BLIND_INSCRIBE_RISK` extra blind failure chance, `FIELD_STATION_XP_MULTIPLIER` XP.
  Windows get `ModalWindow` and are blocked with a hostile within `STATION_HOSTILE_RADIUS`.
- **Inscribing** at a rune desk/stone (`InteractIntent`): choose a known
  ability and an empty matching slot (`AbilityFits`, active/passive kind) on the equipped weapon
  or armor; pay `rune_ink_cost(tier, Rune Inscribing level)` Rune Ink; write
  `Inscription::Ability` into the `ItemInstance`; Rune Inscribing XP. Overwriting a slot is
  allowed (with confirmation). A simple window inside this module is fine.
- **Blind inscribing** an unread rune: costs ink, consumes the rune, rolls
  `blind_inscribe_chances`. Outcomes: success (inscribed and learned), shattered, backfire,
  or `Inscription::Cursed(curse)` in the slot. Expose a curse-removal function for the rune
  teacher.
- **Behaviours:** implement the M1 ability behaviours in combat's ability framework (task 6):
  actives on Q/W/E/D, passives while equipped. Curses apply their harmful passive.
  Requirements are checked at use against effective stats (combat does the gating).
- Unit tests: slot matching, ink cost, blind outcome distribution for a fixed seed.
- **Demo:** player with runes, ink, a desk and dummies.

## Module APIs (round 3)
Messages, components and system sets that belong to one module now live in that module's
`api.rs`; `core` keeps the shared vocabulary. Read "Module APIs" in `CLAUDE.md` and put what
other modules need from yours in your own `api.rs`. `tests/module_boundaries.rs` checks that you
reach other modules only through `crate::<module>::api`.
- `AbilityLearned` is yours: it is in `runes::api` (still a stub). Spell behaviours react to
  `combat::api::AbilityCast`.

## Done when
Reading teaches abilities (sometimes with mishaps), inscribing costs ink and respects slot
rules, blind inscribing can succeed or curse, and inscribed abilities cast with Q/W/E/D.
