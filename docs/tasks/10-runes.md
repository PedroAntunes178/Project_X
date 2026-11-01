# Task 10: Runes & spells

**Owns:** `src/runes/`, `src/content/runes.rs` (new; add it to `content/mod.rs`),
`examples/runes_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Runes and spells") first.

## Goal
Learn spells from runes (with risk), inscribe them into weapon/armor slots, cast them.

## Requirements
- M1 runes (`ItemKind::Rune`): 1–2 per weapon family (sword techniques, staff spells) and 1
  armor rune; at least one passive. Each names its spell behaviour (`RuneInfo::spell`).
- **Reading:** using an unread rune rolls a mishap chance from Rune Reading level vs rune tier
  (formula from progression). Mishaps: backfire damage, a curse status, the wrong spell, or the
  rune shatters. Success marks the spell as known (a `KnownSpells` component in this module).
  Rune teacher (NPC task) can read safely for a fee: expose a function/message for it.
- **Inscribing** at a rune desk: put a known spell into a matching empty slot of the equipped
  weapon or armor (`ItemInstance::active_runes` / `passive_runes`), respecting `RuneFits` and
  slot kind. Gives Rune Inscribing XP.
- **Spells:** implement the spell behaviours in the framework from task 6 (actives) and apply
  passives while equipped. Use `ApplyStatus` for effects like burning.
- **Demo:** a player with runes, a desk, and dummies.

## Done when
Reading can fail in each mishap way, inscribing respects slot rules, Q/W/E/D cast inscribed spells.
