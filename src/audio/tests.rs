//! Audio tests: the pure rules first, then the WAV decoder and the content's files, then the
//! plugin in a headless app (no window, no sound device: sounds are spawned but never heard).

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::audio::PlaybackMode;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::listener::{AudioListener, EAR_HEIGHT, listener_position};
use super::music::MusicDirector;
use super::pcm::{WavError, parse_wav};
use super::playback::{Fade, PlayingSound};
use super::rules::*;
use super::*;
use crate::animation::api::FootPlanted;
use crate::content::BaseContentPlugin;
use crate::content::biomes::{FROST_CAVERNS, TOWER_ARENA, VERDANT_RUINS};
use crate::content::items::{HEALING_POTION, RETURNING_FEATHER, SWORD_ITEM};
use crate::content::sounds::*;
use crate::core::CorePlugin;
use crate::core::audio::{MonsterSounds, SoundCategory, SoundDef};
use crate::core::biomes::BiomeDef;
use crate::core::components::{Health, Model, Player, Station};
use crate::core::grid::{FloorGenerator, FloorGrid, StationKind, StationQuality, Terrain};
use crate::core::ids::{ModelId, SoundId};
use crate::core::items::{AttackStyle, ItemDef};
use crate::core::messages::{DamageKind, EntityDied, FloorGenerated, ItemConsumed, PauseRequested};
use crate::core::monsters::MonsterDef;
use crate::core::registry::{RegisterContent, Registry};
use crate::core::rng::RunRng;
use crate::core::settings::{AudioSettings, Settings};
use crate::core::states::{AppState, PauseState, RunState};
use crate::core::tower::FloorKind;
use crate::effects::api::ThrowItemIntent;
use crate::enemies::api::BossPhaseChanged;

// ---------------------------------------------------------------- volume and pause

#[test]
fn volume_is_definition_times_sliders_times_fade_and_ducking() {
    let settings = AudioSettings {
        master: 0.5,
        music: 0.8,
        ambience: 1.0,
        effects: 0.4,
        ui: 1.0,
    };
    let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert!(close(
        mixed_volume(1.0, &settings, SoundCategory::Effects, 1.0, 1.0),
        0.2
    ));
    assert!(close(
        mixed_volume(0.5, &settings, SoundCategory::Music, 1.0, 1.0),
        0.2
    ));
    // Half faded, ducked to a third.
    assert!(close(
        mixed_volume(1.0, &settings, SoundCategory::Ui, 0.5, 1.0 / 3.0),
        0.5 * 0.5 / 3.0
    ));
    // A muted slider silences its category only.
    let muted = AudioSettings {
        music: 0.0,
        ..settings
    };
    assert_eq!(
        mixed_volume(1.0, &muted, SoundCategory::Music, 1.0, 1.0),
        0.0
    );
    assert!(mixed_volume(1.0, &muted, SoundCategory::Effects, 1.0, 1.0) > 0.0);
    // Garbage never reaches the sound card.
    assert_eq!(
        mixed_volume(f32::NAN, &settings, SoundCategory::Ui, 1.0, 1.0),
        0.0
    );
    assert_eq!(
        mixed_volume(1.0, &settings, SoundCategory::Ui, -3.0, 1.0),
        0.0
    );
}

#[test]
fn pause_ducks_music_and_pauses_effects() {
    use SoundCategory::*;
    let paused = Some(PauseState::Paused);
    let frozen = Some(PauseState::Frozen);
    let running = Some(PauseState::Running);

    assert!(duck(Music, paused) < 1.0);
    assert!(duck(Ambience, paused) < 1.0);
    for category in [Music, Ambience, Effects, Ui] {
        assert_eq!(duck(category, running), 1.0);
        assert_eq!(
            duck(category, frozen),
            1.0,
            "windows don't duck {category:?}"
        );
        assert_eq!(duck(category, None), 1.0, "menus don't duck {category:?}");
    }

    assert!(paused_in(Effects, paused));
    assert!(paused_in(Effects, frozen));
    assert!(!paused_in(Effects, running));
    assert!(!paused_in(Effects, None));
    for category in [Music, Ambience, Ui] {
        assert!(!paused_in(category, paused), "{category:?} keeps playing");
    }
}

#[test]
fn spatial_sounds_fade_with_distance() {
    assert_eq!(distance_gain(0.0), 1.0);
    assert_eq!(distance_gain(FULL_VOLUME_RADIUS), 1.0);
    assert!((distance_gain(2.0 * FULL_VOLUME_RADIUS) - 0.25).abs() < 1e-6);
    assert!(audible(10.0));
    assert!(!audible(40.0));
    assert!(!audible(f32::NAN));
}

// ---------------------------------------------------------------- choosing what plays

#[test]
fn variations_and_pitch_stay_in_range_and_all_get_picked() {
    let mut rng = ChaCha8Rng::seed_from_u64(1);
    let mut seen = [false; 4];
    for _ in 0..200 {
        let (index, speed) = pick_variation(4, 0.1, &mut rng);
        seen[index] = true;
        assert!((0.9..=1.1).contains(&speed), "{speed}");
    }
    assert!(seen.iter().all(|&s| s), "every variation is used: {seen:?}");
    assert_eq!(pick_variation(1, 0.0, &mut rng), (0, 1.0));
}

#[test]
fn copies_of_one_sound_are_limited() {
    assert!(may_start(0, None));
    assert!(may_start(MAX_COPIES - 1, Some(1.0)));
    assert!(!may_start(MAX_COPIES, Some(1.0)), "too many playing");
    assert!(!may_start(0, Some(0.0)), "started this very moment");
    assert!(may_start(0, Some(MIN_RESTART_SECS)));
}

#[test]
fn placed_loops_are_the_nearest_few_in_range() {
    let candidates: Vec<Vec3> = (0..10)
        .map(|i| Vec3::new(i as f32 * 3.0, 0.0, 0.0))
        .chain([Vec3::new(1000.0, 0.0, 0.0), Vec3::NAN])
        .collect();
    let chosen = choose_placed_loops(Vec3::new(4.0, 0.0, 0.0), &candidates);
    assert_eq!(chosen.len(), MAX_PLACED_LOOPS);
    assert_eq!(chosen[0], 1, "nearest first (x = 3)");
    assert!(
        chosen.iter().all(|&i| i < 10),
        "far and broken ones skipped"
    );
    assert!(choose_placed_loops(Vec3::splat(500.0), &candidates[..10]).is_empty());
}

fn content() -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    app
}

#[test]
fn every_floor_kind_and_biome_has_music_and_ambience() {
    let app = content();
    let biomes = app.world().resource::<Registry<BiomeDef>>();
    let verdant = biomes.get(VERDANT_RUINS);
    let frost = biomes.get(FROST_CAVERNS);
    let arena = biomes.get(TOWER_ARENA);

    assert_eq!(music_for_floor(FloorKind::Hub, None), Some(MUSIC_HUB));
    assert_eq!(music_for_floor(FloorKind::City, verdant), Some(MUSIC_CITY));
    assert_eq!(
        music_for_floor(FloorKind::Boss, frost),
        Some(MUSIC_TOWER_ARENA)
    );
    assert_eq!(
        music_for_floor(FloorKind::Normal, verdant),
        Some(MUSIC_VERDANT_RUINS)
    );
    assert_eq!(
        music_for_floor(FloorKind::Normal, frost),
        Some(MUSIC_FROST_CAVERNS)
    );

    assert_eq!(
        ambience_for_floor(FloorKind::Normal, frost),
        Some(AMBIENCE_FROST_CAVERNS)
    );
    assert_eq!(
        ambience_for_floor(FloorKind::City, verdant),
        Some(AMBIENCE_VERDANT_RUINS)
    );
    assert_eq!(
        ambience_for_floor(FloorKind::Hub, None),
        Some(AMBIENCE_TOWER_WIND)
    );
    // The arena has no ambience of its own: the tower wind instead.
    assert_eq!(
        ambience_for_floor(FloorKind::Boss, arena),
        Some(AMBIENCE_TOWER_WIND)
    );

    // Every biome that can be a normal floor has music and ambience of its own.
    for biome in biomes.iter().filter(|b| !b.arena_only) {
        assert!(biome.music.is_some(), "{} has no music", biome.id);
        assert!(biome.ambience.is_some(), "{} has no ambience", biome.id);
    }
}

#[test]
fn music_follows_the_game_state() {
    let floor = Some(MUSIC_FROST_CAVERNS);
    assert_eq!(
        desired_music(AppState::MainMenu, floor, false),
        Some(MUSIC_HUB)
    );
    assert_eq!(desired_music(AppState::InRun, floor, false), floor);
    assert_eq!(
        desired_music(AppState::InRun, floor, true),
        Some(MUSIC_BOSS_FURY)
    );
    assert_eq!(desired_music(AppState::RunOver, floor, true), None);
    assert_eq!(
        desired_ambience(AppState::MainMenu, Some(AMBIENCE_TOWER_WIND)),
        None
    );
    assert!(is_last_phase(3, 3));
    assert!(!is_last_phase(2, 3));
    assert!(
        !is_last_phase(1, 1),
        "single-phase bosses never get the fury theme"
    );
}

#[test]
fn footsteps_depend_on_terrain_then_biome() {
    assert_eq!(
        footstep_for(Terrain::ShallowLiquid, Some(VERDANT_RUINS)),
        FOOTSTEP_SPLASH
    );
    assert_eq!(
        footstep_for(Terrain::Bridge, Some(FROST_CAVERNS)),
        FOOTSTEP_WOOD
    );
    assert_eq!(
        footstep_for(Terrain::Ground, Some(VERDANT_RUINS)),
        FOOTSTEP_GRASS
    );
    assert_eq!(
        footstep_for(Terrain::Ramp, Some(FROST_CAVERNS)),
        FOOTSTEP_SNOW
    );
    assert_eq!(
        footstep_for(Terrain::Ground, Some(TOWER_ARENA)),
        FOOTSTEP_GROUND
    );
    assert_eq!(footstep_for(Terrain::StairsDown, None), FOOTSTEP_GROUND);
}

#[test]
fn each_fact_maps_to_its_sound() {
    let growler = MonsterSounds {
        attack: Some(SoundId("growl")),
        hurt: Some(SoundId("yelp")),
        death: Some(SoundId("wail")),
    };
    let melee = Some(AttackStyle::Melee { arc_degrees: 90.0 });
    let staff = Some(AttackStyle::Projectile { speed: 10.0 });

    assert_eq!(attack_sound(Voice::Player, melee), SWING);
    assert_eq!(attack_sound(Voice::Player, staff), STAFF_ATTACK);
    assert_eq!(attack_sound(Voice::Player, None), SWING);
    assert_eq!(
        attack_sound(Voice::Monster(growler), melee),
        SoundId("growl")
    );
    assert_eq!(
        attack_sound(Voice::Monster(MonsterSounds::NONE), melee),
        MONSTER_ATTACK
    );

    assert_eq!(hit_sound(DamageKind::Attack), HIT_MELEE);
    assert_eq!(hit_sound(DamageKind::Ability), HIT_SPELL);
    assert_eq!(hit_sound(DamageKind::Thrown), POTION_SHATTER);
    assert_eq!(hit_sound(DamageKind::Status), DAMAGE_TICK);

    assert_eq!(
        hurt_sound(Voice::Player, DamageKind::Attack),
        Some(PLAYER_HURT)
    );
    assert_eq!(hurt_sound(Voice::Player, DamageKind::Status), None);
    assert_eq!(
        hurt_sound(Voice::Monster(growler), DamageKind::Ability),
        Some(SoundId("yelp"))
    );
    assert_eq!(
        hurt_sound(Voice::Monster(MonsterSounds::NONE), DamageKind::Attack),
        None
    );

    assert_eq!(death_sound(Voice::Player), PLAYER_DEATH);
    assert_eq!(death_sound(Voice::Monster(growler)), SoundId("wail"));
    assert_eq!(
        death_sound(Voice::Monster(MonsterSounds::NONE)),
        MONSTER_DEATH
    );
    assert_eq!(death_sound(Voice::Creature), MONSTER_DEATH);

    let app = content();
    let items = app.world().resource::<Registry<ItemDef>>();
    let kind = |id| &items.get(id).unwrap().kind;
    assert_eq!(
        consumed_sound(kind(HEALING_POTION), false),
        Some(POTION_DRINK)
    );
    assert_eq!(
        consumed_sound(kind(HEALING_POTION), true),
        Some(POTION_THROW)
    );
    assert_eq!(
        consumed_sound(kind(RETURNING_FEATHER), false),
        Some(TOOL_USE)
    );
    assert_eq!(consumed_sound(kind(SWORD_ITEM), false), None);

    assert_eq!(station_loop(StationKind::Cauldron), Some(AMBIENCE_CAULDRON));
    assert_eq!(station_loop(StationKind::Campfire), Some(AMBIENCE_CAMPFIRE));
}

#[test]
fn the_listener_stands_on_the_living_players() {
    let a = Vec3::new(2.0, 0.0, 0.0);
    let b = Vec3::new(4.0, 0.0, 2.0);
    let ears = Vec3::Y * EAR_HEIGHT;
    assert_eq!(
        listener_position(&[a, b], &[a, b]),
        Some(Vec3::new(3.0, 0.0, 1.0) + ears)
    );
    assert_eq!(
        listener_position(&[b], &[a, b]),
        Some(b + ears),
        "dead players don't count"
    );
    assert_eq!(
        listener_position(&[], &[a]),
        Some(a + ears),
        "unless everyone is dead"
    );
    assert_eq!(listener_position(&[], &[]), None);
    assert_eq!(listener_position(&[Vec3::NAN], &[]), None);
}

// ---------------------------------------------------------------- WAV files

/// A minimal WAV file: header, `fmt `, an odd-sized chunk to skip, then `data`.
fn wav_bytes(format: u16, bits: u16, channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend(format.to_le_bytes());
    fmt.extend(channels.to_le_bytes());
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * channels as u32 * bits as u32 / 8).to_le_bytes());
    fmt.extend((channels * bits / 8).to_le_bytes());
    fmt.extend(bits.to_le_bytes());

    let mut body = b"WAVE".to_vec();
    for (name, chunk) in [(b"fmt ", &fmt[..]), (b"LIST", &b"odd"[..]), (b"data", data)] {
        body.extend(name);
        body.extend((chunk.len() as u32).to_le_bytes());
        body.extend(chunk);
        if chunk.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend((body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

#[test]
fn wav_files_decode_to_samples() {
    let data: Vec<u8> = [0i16, 16384, -32768, 32767]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    let sound = parse_wav(&wav_bytes(1, 16, 1, 22050, &data)).unwrap();
    assert_eq!(sound.sample_rate, 22050);
    assert_eq!(sound.channels, 1);
    assert_eq!(&sound.samples[..3], &[0.0, 0.5, -1.0]);
    assert!(sound.samples[3] > 0.999);

    // 8-bit is unsigned (128 = silence); stereo frames halve the duration.
    let sound = parse_wav(&wav_bytes(1, 8, 2, 4, &[128, 0, 255, 128])).unwrap();
    assert_eq!(sound.samples[0], 0.0);
    assert_eq!(sound.samples[1], -1.0);
    assert_eq!(sound.duration(), Duration::from_millis(500));

    let floats: Vec<u8> = [0.25f32, -0.5]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    let sound = parse_wav(&wav_bytes(3, 32, 1, 8000, &floats)).unwrap();
    assert_eq!(&sound.samples[..], &[0.25, -0.5]);
}

#[test]
fn broken_wav_files_are_errors_not_crashes() {
    assert!(matches!(parse_wav(b""), Err(WavError::Malformed(_))));
    assert!(matches!(
        parse_wav(b"OggS not a wav"),
        Err(WavError::Malformed(_))
    ));
    assert!(matches!(
        parse_wav(&wav_bytes(1, 24, 1, 8000, &[0; 6])),
        Err(WavError::Unsupported { bits: 24, .. })
    ));
    // Cut off in the middle of the header.
    let whole = wav_bytes(1, 16, 1, 8000, &[0; 8]);
    for len in [12, 20, 30] {
        assert!(parse_wav(&whole[..len]).is_err(), "{len} bytes");
    }
}

#[test]
fn every_sound_file_exists_and_decodes() {
    let app = content();
    let sounds = app.world().resource::<Registry<SoundDef>>();
    let mut files = 0;
    for def in sounds.iter() {
        assert!(!def.files.is_empty(), "{} has no files", def.id);
        assert!(def.validate().is_ok(), "{}: {:?}", def.id, def.validate());
        for path in def.files {
            let bytes = std::fs::read(format!("assets/{path}"))
                .unwrap_or_else(|e| panic!("{}: {path}: {e}", def.id));
            let sound = parse_wav(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert!(sound.duration() > Duration::ZERO, "{path} is empty");
            files += 1;
        }
    }
    assert!(files > 50);
}

#[test]
fn sound_tables_and_ui_sounds_are_consistent() {
    let app = content();
    let sounds = app.world().resource::<Registry<SoundDef>>();
    let tables = FOOTSTEPS_BY_TERRAIN
        .iter()
        .map(|(_, s)| *s)
        .chain(GROUND_STEPS_BY_BIOME.iter().map(|(_, s)| *s))
        .chain(STATION_LOOPS.iter().map(|(_, s)| *s));
    for sound in tables {
        assert!(sounds.contains(sound), "table names unknown sound {sound}");
    }
    for sound in [
        UI_CLICK,
        UI_HOVER,
        UI_WINDOW_OPEN,
        UI_WINDOW_CLOSE,
        UI_ERROR,
        UI_TOAST,
    ] {
        let def = sounds.get(sound).unwrap();
        assert_eq!(def.category, SoundCategory::Ui, "{sound}");
        assert!(!def.spatial && !def.looping, "{sound}");
    }
    for sound in STATION_LOOPS
        .iter()
        .map(|(_, s)| *s)
        .chain([AMBIENCE_WATER])
    {
        let def = sounds.get(sound).unwrap();
        assert!(def.spatial && def.looping, "{sound} is a placed loop");
    }
}

// ---------------------------------------------------------------- the plugin, headless

/// Core, content and audio with an asset server but no sound device: sound entities are
/// spawned (and checked here) but nothing is heard.
fn audio_app() -> App {
    audio_app_with(|_| {})
}

/// `audio_app`, with extra plugins added before the first update.
fn audio_app_with(extra: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::state::app::StatesPlugin,
        bevy::transform::TransformPlugin,
        AssetPlugin::default(),
    ))
    .add_plugins((CorePlugin, BaseContentPlugin, SoundPlugin));
    extra(&mut app);
    app.update();
    app
}

fn playing(app: &mut App) -> Vec<(PlayingSound, PlaybackSettings, Option<Fade>)> {
    app.world_mut()
        .query::<(&PlayingSound, &PlaybackSettings, Option<&Fade>)>()
        .iter(app.world())
        .map(|(s, p, f)| (*s, *p, f.copied()))
        .collect()
}

fn count(app: &mut App, sound: SoundId) -> usize {
    playing(app)
        .iter()
        .filter(|(s, _, _)| s.sound == sound)
        .count()
}

fn play(app: &mut App, sound: SoundId, at: Option<Vec3>) {
    app.world_mut().write_message(api::PlaySound { sound, at });
}

#[test]
fn play_sound_starts_a_3d_sound_at_the_mixed_volume() {
    let mut app = audio_app();
    play(&mut app, SWING, Some(Vec3::new(1.0, 0.0, 0.0)));
    play(&mut app, UI_CLICK, Some(Vec3::new(1.0, 0.0, 0.0)));
    app.update();

    let sounds = playing(&mut app);
    let (swing, settings, _) = sounds.iter().find(|(s, _, _)| s.sound == SWING).unwrap();
    assert_eq!(swing.category, SoundCategory::Effects);
    assert!(settings.spatial);
    assert!(
        matches!(settings.mode, PlaybackMode::Despawn),
        "one-shots clean up"
    );
    let expected = 0.6 * AudioSettings::default().volume(SoundCategory::Effects);
    assert!((settings.volume.to_linear() - expected).abs() < 1e-4);
    assert!(
        (0.9..=1.1).contains(&settings.speed),
        "pitch jitter within ±10%"
    );

    let (_, click, _) = sounds.iter().find(|(s, _, _)| s.sound == UI_CLICK).unwrap();
    assert!(!click.spatial, "UI sounds are flat even with a position");
}

#[test]
fn volume_sliders_apply_to_new_sounds() {
    let mut app = audio_app();
    app.world_mut().resource_mut::<Settings>().audio.effects = 0.0;
    play(&mut app, SWING, None);
    app.update();
    let (_, settings, _) = playing(&mut app)[0];
    assert_eq!(settings.volume.to_linear(), 0.0);
}

#[test]
fn a_burst_of_the_same_sound_plays_a_few_copies_at_most() {
    let mut app = audio_app();
    for round in 0..5 {
        for _ in 0..10 {
            play(&mut app, HIT_MELEE, Some(Vec3::ZERO));
        }
        app.update();
        // One per frame (they'd sound like one anyway), never more than MAX_COPIES at once.
        assert_eq!(count(&mut app, HIT_MELEE), (round + 1).min(MAX_COPIES));
        std::thread::sleep(Duration::from_secs_f32(MIN_RESTART_SECS * 1.5));
    }
}

#[test]
fn faraway_sounds_are_skipped() {
    let mut app = audio_app();
    play(&mut app, SWING, Some(Vec3::new(500.0, 0.0, 0.0)));
    app.update();
    assert_eq!(count(&mut app, SWING), 0);
}

#[test]
fn silent_unknown_and_missing_sounds_never_crash() {
    let mut app = audio_app();
    app.register_content(SoundDef {
        id: SoundId("test_silent"),
        category: SoundCategory::Effects,
        files: &[],
        volume: 1.0,
        pitch_variation: 0.0,
        spatial: false,
        looping: false,
    });
    app.register_content(SoundDef {
        id: SoundId("test_missing"),
        files: &["audio/does_not_exist.wav"],
        ..app
            .world()
            .resource::<Registry<SoundDef>>()
            .get(SoundId("test_silent"))
            .unwrap()
            .clone()
    });
    for _ in 0..3 {
        play(&mut app, SoundId("test_silent"), None);
        play(&mut app, SoundId("not_registered"), None);
        app.update();
    }
    let tests = [SoundId("test_silent"), SoundId("not_registered")];
    assert!(
        playing(&mut app)
            .iter()
            .all(|(s, _, _)| !tests.contains(&s.sound))
    );

    // A missing file: tried once, dropped when loading fails, then skipped.
    play(&mut app, SoundId("test_missing"), None);
    app.update();
    assert_eq!(count(&mut app, SoundId("test_missing")), 1);
    for _ in 0..200 {
        app.update();
        if count(&mut app, SoundId("test_missing")) == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        count(&mut app, SoundId("test_missing")),
        0,
        "failed load dropped"
    );
    std::thread::sleep(Duration::from_millis(60));
    play(&mut app, SoundId("test_missing"), None);
    app.update();
    assert_eq!(
        count(&mut app, SoundId("test_missing")),
        0,
        "known broken: skipped"
    );
}

#[test]
fn footsteps_and_deaths_react_to_gameplay_messages() {
    let mut app = audio_app();
    app.world_mut().write_message(FootPlanted {
        entity: Entity::PLACEHOLDER,
        position: Vec3::ZERO,
        terrain: Terrain::ShallowLiquid,
    });

    // A monster appears (its voice is learned), then dies and is despawned the same tick.
    let monster = app
        .world()
        .resource::<Registry<MonsterDef>>()
        .iter()
        .next()
        .cloned()
        .unwrap();
    let entity = app
        .world_mut()
        .spawn((
            Health::new(10.0),
            Model(monster.model),
            Transform::default(),
        ))
        .id();
    app.update();
    app.world_mut().despawn(entity);
    app.world_mut().write_message(EntityDied {
        entity,
        killer: None,
        position: Vec3::ZERO,
    });
    app.update();

    assert_eq!(count(&mut app, FOOTSTEP_SPLASH), 1);
    let death = monster.sounds.death.unwrap_or(MONSTER_DEATH);
    assert_eq!(
        count(&mut app, death),
        1,
        "the monster's death, not the player's"
    );
    assert_eq!(count(&mut app, PLAYER_DEATH), 0);
}

#[test]
fn thrown_potions_whoosh_and_drunk_ones_glug() {
    let mut app = audio_app();
    let thrower = app.world_mut().spawn(Transform::default()).id();
    let drinker = app.world_mut().spawn(Transform::default()).id();
    app.world_mut().write_message(ThrowItemIntent {
        thrower,
        item: HEALING_POTION,
        target: Vec3::X,
    });
    for entity in [thrower, drinker] {
        app.world_mut().write_message(ItemConsumed {
            entity,
            item: HEALING_POTION,
        });
    }
    app.update();
    assert_eq!(count(&mut app, POTION_THROW), 1);
    assert_eq!(count(&mut app, POTION_DRINK), 1);
}

/// Puts the app in a run on a floor of `kind` (and `biome`) and announces it.
fn enter_floor(
    app: &mut App,
    depth: u32,
    kind: FloorKind,
    biome: Option<crate::core::ids::BiomeId>,
) {
    {
        let mut run = app.world_mut().resource_mut::<RunState>();
        run.depth = depth;
        let floor = &mut run.plan.floors[depth as usize];
        floor.kind = kind;
        floor.biome = biome;
    }
    app.world_mut().write_message(FloorGenerated { depth });
    app.update();
}

fn in_run_app() -> App {
    let mut app = audio_app();
    app.insert_state(AppState::InRun);
    app.update();
    app
}

#[test]
fn music_and_ambience_crossfade_on_floor_changes() {
    let mut app = in_run_app();
    enter_floor(&mut app, 1, FloorKind::Normal, Some(VERDANT_RUINS));
    let director = app.world().resource::<MusicDirector>();
    assert_eq!(director.music.sound, Some(MUSIC_VERDANT_RUINS));
    assert_eq!(director.ambience.sound, Some(AMBIENCE_VERDANT_RUINS));
    let (music, settings, fade) = playing(&mut app)
        .into_iter()
        .find(|(s, _, _)| s.sound == MUSIC_VERDANT_RUINS)
        .unwrap();
    assert!(music.looping && matches!(settings.mode, PlaybackMode::Loop));
    assert_eq!(fade.unwrap().target, 1.0, "fading in");

    enter_floor(&mut app, 2, FloorKind::Normal, Some(FROST_CAVERNS));
    let sounds = playing(&mut app);
    let fade_of = |id| {
        sounds
            .iter()
            .find(|(s, _, _)| s.sound == id)
            .and_then(|(_, _, f)| *f)
    };
    // The old track fades out (it may already be gone: it had barely faded in).
    assert!(fade_of(MUSIC_VERDANT_RUINS).is_none_or(|f| f.target == 0.0 && f.despawn_when_silent));
    assert_eq!(
        fade_of(MUSIC_FROST_CAVERNS).unwrap().target,
        1.0,
        "new track fades in"
    );

    // The same music on the next floor keeps playing (no restart).
    enter_floor(&mut app, 3, FloorKind::Normal, Some(FROST_CAVERNS));
    assert_eq!(count(&mut app, MUSIC_FROST_CAVERNS), 1);

    // A boss's last phase switches to the fury theme.
    app.world_mut().write_message(BossPhaseChanged {
        boss: Entity::PLACEHOLDER,
        phase: 2,
        total: 2,
    });
    app.update();
    assert_eq!(
        app.world().resource::<MusicDirector>().music.sound,
        Some(MUSIC_BOSS_FURY)
    );
}

#[test]
fn pausing_pauses_new_effects_but_not_ui_sounds() {
    let mut app = in_run_app();
    app.world_mut()
        .write_message(PauseRequested { paused: true });
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<PauseState>>().get(),
        PauseState::Paused
    );
    play(&mut app, SWING, None);
    play(&mut app, UI_CLICK, None);
    app.update();
    let sounds = playing(&mut app);
    let paused = |id| {
        sounds
            .iter()
            .find(|(s, _, _)| s.sound == id)
            .unwrap()
            .1
            .paused
    };
    assert!(paused(SWING));
    assert!(!paused(UI_CLICK));
}

#[test]
fn stations_and_water_near_the_listener_play_loops() {
    let mut app = in_run_app();
    let mut grid = FloorGrid::lattice(1, 6, 6);
    let wet = grid.ids().nth(7).unwrap();
    grid.point_mut(wet).terrain = Terrain::Liquid;
    app.insert_resource(grid);
    app.world_mut().spawn((Player, Transform::default()));
    app.world_mut().spawn((
        Station {
            kind: StationKind::Campfire,
            quality: StationQuality::Field,
        },
        Transform::from_xyz(3.0, 0.0, 0.0),
    ));
    app.world_mut().spawn((
        Station {
            kind: StationKind::Cauldron,
            quality: StationQuality::City,
        },
        Transform::from_xyz(200.0, 0.0, 0.0),
    ));
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(count(&mut app, AMBIENCE_CAMPFIRE), 1);
    assert_eq!(count(&mut app, AMBIENCE_WATER), 1);
    assert_eq!(count(&mut app, AMBIENCE_CAULDRON), 0, "too far away");

    // Walk to the cauldron: the campfire and water fade out, the cauldron fades in.
    let mut players = app
        .world_mut()
        .query_filtered::<&mut Transform, With<Player>>();
    for mut transform in players.iter_mut(app.world_mut()) {
        transform.translation = Vec3::new(199.0, 0.0, 0.0);
    }
    for _ in 0..3 {
        app.update();
    }
    let sounds = playing(&mut app);
    let target = |id| {
        sounds
            .iter()
            .find(|(s, _, _)| s.sound == id)
            .and_then(|(_, _, f)| f.map(|f| f.target))
    };
    assert_eq!(target(AMBIENCE_CAULDRON), Some(1.0));
    assert_eq!(target(AMBIENCE_CAMPFIRE), Some(0.0));
}

#[test]
fn the_listener_follows_the_player() {
    let mut app = audio_app();
    app.world_mut()
        .spawn((Player, Transform::from_xyz(5.0, 0.0, -2.0)));
    app.update();
    app.update();
    let mut listener = app
        .world_mut()
        .query_filtered::<&Transform, With<AudioListener>>();
    let ears = listener.single(app.world()).unwrap().translation;
    assert_eq!(ears, Vec3::new(5.0, EAR_HEIGHT, -2.0));
}

/// Sound randomness never touches the run's randomness: generating a floor gives the same
/// layout before and after playing lots of sounds, and the same as an app without audio.
#[test]
fn playing_sounds_never_changes_a_floor_layout() {
    let generate = |app: &App, plan| {
        let generator = *app.world().resource::<FloorGenerator>();
        let grid: FloorGrid = (generator.0)(app.world(), &RunRng::new(42), plan, 3);
        // The layout itself (the grid's lookup tables are HashMaps, printed in any order).
        format!("{:?} {:?} {:?}", grid.points, grid.quads, grid.spawns)
    };

    let mut with_audio = audio_app_with(|app| {
        app.add_plugins(crate::world_gen::WorldGenPlugin);
    });
    let plan = with_audio.world().resource::<RunState>().plan.clone();
    let before = generate(&with_audio, &plan);
    for i in 0..50 {
        play(&mut with_audio, FOOTSTEP_GRASS, Some(Vec3::ZERO));
        play(
            &mut with_audio,
            SoundId(["swing", "hit_melee", "coins"][i % 3]),
            None,
        );
        with_audio.update();
    }
    let after = generate(&with_audio, &plan);
    assert_eq!(before, after);

    // The same app without the audio module.
    let mut without_audio = App::new();
    without_audio
        .add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::transform::TransformPlugin,
            AssetPlugin::default(),
        ))
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            crate::world_gen::WorldGenPlugin,
        ));
    without_audio.update();
    assert_eq!(generate(&without_audio, &plan), after);
}

#[test]
fn model_ids_without_monsters_are_plain_creatures() {
    let mut app = audio_app();
    let entity = app
        .world_mut()
        .spawn((
            Health::new(5.0),
            Model(ModelId("training_dummy")),
            Transform::default(),
        ))
        .id();
    app.update();
    app.world_mut().despawn(entity);
    app.world_mut().write_message(EntityDied {
        entity,
        killer: None,
        position: Vec3::ZERO,
    });
    app.update();
    assert_eq!(count(&mut app, MONSTER_DEATH), 1);
}
