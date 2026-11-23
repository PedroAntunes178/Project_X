# Task 20: Audio

**Owns:** `src/audio/`, `src/content/sounds.rs`, `assets/audio/`, `examples/audio_demo.rs`.
**Round:** 3 (alongside animation; footsteps arrive through the `FootPlanted` message).
Read `CLAUDE.md` and `docs/design/game-design.md` ("Audio") first. Study `core/audio.rs`
(`SoundDef`, `SoundCategory`, `MonsterSounds`), `core/settings.rs` (`AudioSettings`),
`core/messages.rs` and the Bevy audio examples (`examples/audio/`, including spatial audio).

## Goal
Music, ambience and sound effects that react to the game, from data, without touching gameplay.

## Requirements
- **Assets:** find CC0 placeholder sounds (e.g. Kenney audio packs; sfxr/jsfxr-style generated
  effects) and put them under `assets/audio/` with `assets/audio/LICENSES.md` listing source and
  license for every file. Fill in `content/sounds.rs` (music and ambience for both biomes, the
  arena and hub/city themes; footsteps per terrain kind; swing, hit, spell, potion shatter,
  pickup, level-up, death, UI click). Keep files small (`.ogg`).
- **Playback** (`SoundPlugin`, all in `Update`):
  - pick a random file and pitch within `pitch_variation`, using a non-seeded RNG (never
    `RunRng`); volume = `SoundDef::volume` × `Settings::audio.volume(category)`;
  - spatial sounds play at their position with a `SpatialListener` on the camera or player;
  - silent placeholders (no files) are logged once, never crash.
- **Music:** on `FloorGenerated`, crossfade to the floor's biome music (hub/city/boss themes by
  floor kind); duck while `PauseState::Paused`; respect the volume sliders live.
- **Ambience:** the biome's ambience loop; placed loops for stations (cauldron bubbling,
  campfire) and liquids near the listener (limit how many play at once).
- **Effects:** react to existing messages: `FootPlanted` (by terrain), `AttackStarted`,
  `DamageDealt` (by kind), `EntityDied` (monster sounds from `MonsterDef::sounds`, else
  generic), `ItemGained`, `ItemConsumed`, `PotionIdentified`, `SkillLeveledUp`, `PlaySound`.
  Limit simultaneous copies of the same sound (no ear-splitting stacks of hits).
- **Tests:** volume math, sound selection never uses `RunRng` (generate a floor with and without
  sounds: same layout), placeholder handling.
- **Demo:** buttons/keys to switch biome music, trigger each effect, walk a listener around
  3D sources, and move the volume sliders.

## Module APIs (round 3)
Messages, components and system sets that belong to one module now live in that module's
`api.rs`; `core` keeps the shared vocabulary. Read "Module APIs" in `CLAUDE.md` and put what
other modules need from yours in your own `api.rs`. `tests/module_boundaries.rs` checks that you
reach other modules only through `crate::<module>::api`.
- Already there for you: `animation::api::FootPlanted`, `enemies::api::BossPhaseChanged`
  (music change), `progression::api::SkillLeveledUp`, `effects::api::PotionIdentified`.
  `PlaySound` is yours: it is in `audio::api` (register it with `api::register`).

## Done when
Every biome has music and ambience, the main actions make sounds, volume sliders work, and the
demo shows 3D sounds placed correctly.
