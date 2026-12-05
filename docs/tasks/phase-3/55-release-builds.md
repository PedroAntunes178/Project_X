# Task 55: Release builds

**Touches:**
- `Cargo.toml` (a release profile; a build dependency for the Windows icon, in stage B);
- `tools/release/` (new: the script and its README);
- `assets/icon/` (new);
- `build.rs` (stage B, the Windows icon);
- the main menu in `src/ui/` (the version number, stage B);
- `src/persistence/` (a save compatibility test, stage B);
- docs: `docs/design/menus-and-saves.md` ("Profiles and saves").

**After:** — (stage A); tasks 39–54 (stage B). **Round:** 2 (stage A), 7 (stage B).

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/README.md` ("Scope": the demo) and `docs/design/menus-and-saves.md`;
- `Cargo.toml`, `src/main.rs` and `src/persistence/files.rs` (where saves go on each system).

## Goal
A demo of the game for friends on macOS, Linux and Windows, built by a shell script without
GitHub or any CI. The owner has a Mac, a Windows machine and a Linux machine to test on.

## Stage A: builds early
- **A release profile:** optimised, with thin LTO and stripped symbols. Measure the build time
  and the binary size.
- **`tools/release/build.sh`:** builds and packages:
  - **macOS:** an unsigned `.app` bundle with the game and its assets, for Apple Silicon (a
    universal binary if it's easy).
  - **Windows:** a `.zip` with the `.exe` and the assets. Try cross-building from the Mac first:
    the `x86_64-pc-windows-gnu` target with mingw-w64, or `cargo-xwin`.
  - **Linux:** a `.tar.gz` for x86_64. Cross-building needs Linux's ALSA and udev libraries, so
    use Docker (`cross`) if it's installed; otherwise the script runs on the Linux machine.

  The same script, run on the Windows machine (Git Bash) or the Linux machine, builds that
  machine's version. Write down how in `tools/release/README.md`.
- **Assets:** ship only what the game loads.
  - Leave out the gitignored KayKit originals (`assets/The Complete KayKit Collection v8/`), `bug_reports/`
    and anything else the game doesn't load.
  - Make sure the game finds its assets inside the `.app` and next to the `.exe`.
- **The owner's test:** the owner runs each build on its machine and plays to floor 1. Fix what
  breaks.

## Stage B: the demo
- **The version number** (from `Cargo.toml`) shows in the main menu.
- **The app icon:** `.icns` for macOS, `.ico` embedded in the `.exe`, and a `.png` with a
  `.desktop` file for Linux. Ask the owner for the icon, or propose one.
- **Saves survive updates:** a test loads saves written by the previous version
  (`menus-and-saves.md`).
- **A short read-me for friends:** how to open it (an unsigned Mac app opens with right-click →
  Open), the controls, and how to send a bug report (F9).
- **The packages:** build all three and hand them to the owner.

## Done when
- **Stage A:** the script builds all three versions, and the owner has run each on its machine.
- **Stage B:** the demo packages have the version, the icon and the read-me, and the save test
  passes.
- All tests pass and clippy shows no warnings.
