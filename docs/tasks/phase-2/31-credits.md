# Task 31: Credits

**Touches:** `src/ui/` (a credits screen and a main menu button), `CREDITS.md` (new, at the
project root), `docs/design/game-design.md` ("Saves, menus, leaderboard").
**Round:** 4 (any time; it's small). Read `CLAUDE.md`, `docs/tasks/phase-2/README.md` and
`src/ui/menu.rs` first.

## Goal
A credits screen that recognises everyone who made the game, reachable from the main menu, plus
the same text in `CREDITS.md`.

## Content
Ask the owner to confirm names and wording before finishing. Draft:
- **Created by** Pedro Antunes (design, programming, direction).
- **Ideas and support** Elīna Kalniņa.
- **3D art** Kay Lousberg, KayKit (www.kaylousberg.com), CC0. List the packs used (from
  `assets/models/LICENSES.md`).
- **Made with AI assistance:** code and documentation written with Claude (Anthropic), directed
  and reviewed by the owner. Say what AI was used for, plainly.
- **Engine** Bevy (bevyengine.org) and the Rust crates in `Cargo.toml` that need attribution
  (check their licenses).
- **Sounds:** the generated placeholders (`assets/audio/LICENSES.md`), and later real sounds.
- **Thanks** to playtesters (empty for now, easy to add to).

## Requirements
- A **Credits** button in the main menu opens a scrolling credits screen; Esc or Back returns.
  It slowly auto-scrolls and can be scrolled by hand (mouse wheel, keyboard, later gamepad).
- Names with special letters (Elīna Kalniņa) must render correctly: check the UI font has the
  glyphs (ī, ņ); switch or add a font if not.
- The credits text lives in one place (a content file or a const list in `ui`), and
  `CREDITS.md` matches it; add a test that both list the same names if that's easy.
- Optional: also show the credits after a victory, before the run-over screen.

## Done when
The main menu has a Credits button, the screen shows every name correctly, the owner approved
the wording, and `CREDITS.md` exists.
