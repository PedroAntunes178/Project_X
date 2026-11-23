//! The audio module's decisions as pure functions (no ECS, no side effects): volume mixing,
//! picking a variation, limiting copies, and which sound goes with which fact. The systems in
//! the other files only gather inputs and apply the answers, so all of this is unit-tested.

use bevy::prelude::*;
use rand::{Rng, RngExt};

use crate::content::sounds::{
    AMBIENCE_TOWER_WIND, DAMAGE_TICK, FOOD_EAT, FOOTSTEP_GROUND, FOOTSTEPS_BY_TERRAIN, HIT_MELEE,
    HIT_SPELL, MONSTER_ATTACK, MONSTER_DEATH, MUSIC_BOSS_FURY, MUSIC_CITY, MUSIC_HUB,
    MUSIC_TOWER_ARENA, PLAYER_DEATH, PLAYER_HURT, POTION_DRINK, POTION_THROW, STAFF_ATTACK,
    STATION_LOOPS, SWING, TOOL_USE,
};
use crate::core::audio::{MonsterSounds, SoundCategory};
use crate::core::biomes::BiomeDef;
use crate::core::grid::{StationKind, Terrain};
use crate::core::ids::SoundId;
use crate::core::items::{AttackStyle, ItemKind};
use crate::core::messages::DamageKind;
use crate::core::settings::AudioSettings;
use crate::core::states::{AppState, PauseState};
use crate::core::tower::FloorKind;

// ---------------------------------------------------------------- tuning

/// At most this many copies of one sound play at once (no ear-splitting stacks of hits when
/// ten monsters get struck by the same spell).
pub const MAX_COPIES: usize = 3;
/// The same sound can't start again sooner than this (two hits in the same frame sound like one
/// loud, phasey hit anyway).
pub const MIN_RESTART_SECS: f32 = 0.05;
/// 3D sounds play at full volume within this distance of the listener, then fade with the
/// square of the distance: half volume at ~1.4×, a quarter at 2× this radius.
pub const FULL_VOLUME_RADIUS: f32 = 4.0;
/// 3D one-shots quieter than this share of full volume because of distance are not played at
/// all (about 28 m away with `FULL_VOLUME_RADIUS` = 4 m).
pub const MIN_AUDIBLE_GAIN: f32 = 0.02;
/// How long music takes to crossfade into the next track.
pub const MUSIC_FADE_SECS: f32 = 2.5;
/// How long the floor's ambience bed takes to fade in or out.
pub const AMBIENCE_FADE_SECS: f32 = 2.0;
/// Placed loops (stations, water) fade in/out this fast as you walk in and out of range.
pub const PLACED_LOOP_FADE_SECS: f32 = 0.75;
/// Placed loops are considered within this distance of the listener...
pub const PLACED_LOOP_RADIUS: f32 = 16.0;
/// ...and at most this many play at once (the nearest ones).
pub const MAX_PLACED_LOOPS: usize = 4;
/// A one-shot that hasn't started after this long (no audio device, file never loaded) is
/// dropped, so it doesn't count against `MAX_COPIES` forever.
pub const START_TIMEOUT_SECS: f32 = 5.0;
/// Under the pause menu, music and ambience keep playing at this share of their volume.
pub const PAUSED_MUSIC_DUCK: f32 = 0.35;
pub const PAUSED_AMBIENCE_DUCK: f32 = 0.5;

// ---------------------------------------------------------------- volume and pause

/// The final linear volume of a playing sound:
/// `SoundDef::volume` × the player's slider for its category (× master) × its fade × ducking.
pub fn mixed_volume(
    def_volume: f32,
    settings: &AudioSettings,
    category: SoundCategory,
    fade: f32,
    duck: f32,
) -> f32 {
    let volume = def_volume * settings.volume(category) * fade.clamp(0.0, 1.0) * duck;
    if volume.is_finite() {
        volume.max(0.0)
    } else {
        0.0
    }
}

/// How much a category is turned down in the current pause state. `None` = not in a run.
///
/// - Pause menu (`Paused`): music and ambience keep playing, quieter, so the game doesn't feel
///   dead; effects are paused (see `paused_in`); UI sounds are untouched.
/// - Window open in single-player (`Frozen`): nothing is ducked; the music is the backdrop to
///   browsing the inventory.
pub fn duck(category: SoundCategory, pause: Option<PauseState>) -> f32 {
    match (pause, category) {
        (Some(PauseState::Paused), SoundCategory::Music) => PAUSED_MUSIC_DUCK,
        (Some(PauseState::Paused), SoundCategory::Ambience) => PAUSED_AMBIENCE_DUCK,
        _ => 1.0,
    }
}

/// Whether sounds of `category` are paused (and resume where they left off) in this pause state.
/// Effects belong to the game world, which stands still under the pause menu *and* while a
/// window freezes single-player; a swing whoosh stops mid-air like the swing itself.
pub fn paused_in(category: SoundCategory, pause: Option<PauseState>) -> bool {
    category == SoundCategory::Effects
        && matches!(pause, Some(PauseState::Paused | PauseState::Frozen))
}

/// How loud a 3D sound at `distance` is, as Bevy computes it (see `SpatialScale` in
/// `playback.rs`): full volume up to `FULL_VOLUME_RADIUS`, then inverse-square.
pub fn distance_gain(distance: f32) -> f32 {
    let scaled = distance / FULL_VOLUME_RADIUS;
    (1.0 / (scaled * scaled)).min(1.0)
}

/// Whether a 3D one-shot this far from the listener is worth playing.
pub fn audible(distance: f32) -> bool {
    distance.is_finite() && distance_gain(distance) >= MIN_AUDIBLE_GAIN
}

// ---------------------------------------------------------------- choosing what plays

/// Picks which file of a sound to play and its playback speed (speed = pitch: 1.1 is 10%
/// higher). Uses the cosmetic RNG it is given, never `RunRng`.
pub fn pick_variation(file_count: usize, pitch_variation: f32, rng: &mut impl Rng) -> (usize, f32) {
    let index = if file_count > 1 {
        rng.random_range(0..file_count)
    } else {
        0
    };
    let speed = if pitch_variation > 0.0 {
        1.0 + rng.random_range(-pitch_variation..=pitch_variation)
    } else {
        1.0
    };
    (index, speed)
}

/// Whether another copy of a sound may start: fewer than `MAX_COPIES` are playing and the last
/// one started at least `MIN_RESTART_SECS` ago.
pub fn may_start(playing: usize, secs_since_last: Option<f32>) -> bool {
    playing < MAX_COPIES && secs_since_last.is_none_or(|secs| secs >= MIN_RESTART_SECS)
}

/// The indices of the placed loops to play: the `MAX_PLACED_LOOPS` candidates nearest to the
/// listener within `PLACED_LOOP_RADIUS`, nearest first.
pub fn choose_placed_loops(listener: Vec3, candidates: &[Vec3]) -> Vec<usize> {
    let mut near: Vec<(usize, f32)> = candidates
        .iter()
        .enumerate()
        .map(|(i, pos)| (i, pos.distance(listener)))
        .filter(|(_, d)| d.is_finite() && *d <= PLACED_LOOP_RADIUS)
        .collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    near.into_iter()
        .take(MAX_PLACED_LOOPS)
        .map(|(i, _)| i)
        .collect()
}

// ---------------------------------------------------------------- music and ambience

/// The music of a floor: hub and city themes by floor kind, the arena theme on boss floors,
/// otherwise the biome's own music.
pub fn music_for_floor(kind: FloorKind, biome: Option<&BiomeDef>) -> Option<SoundId> {
    match kind {
        FloorKind::Hub => Some(MUSIC_HUB),
        FloorKind::City => Some(MUSIC_CITY),
        FloorKind::Boss => Some(MUSIC_TOWER_ARENA),
        FloorKind::Normal => biome.and_then(|b| b.music),
    }
}

/// The ambience bed of a floor: the biome's, else the wind around the tower.
pub fn ambience_for_floor(kind: FloorKind, biome: Option<&BiomeDef>) -> Option<SoundId> {
    match kind {
        FloorKind::Hub => Some(AMBIENCE_TOWER_WIND),
        _ => biome.and_then(|b| b.ambience).or(Some(AMBIENCE_TOWER_WIND)),
    }
}

/// What should be playing right now. Menus play the hub theme; a run plays the floor's music
/// (or the fury theme once a boss reached its last phase); the run-over screen is silent apart
/// from the victory or defeat sting.
pub fn desired_music(state: AppState, floor_music: Option<SoundId>, fury: bool) -> Option<SoundId> {
    match state {
        AppState::MainMenu | AppState::CharacterSelect => Some(MUSIC_HUB),
        AppState::InRun if fury => Some(MUSIC_BOSS_FURY),
        AppState::InRun => floor_music,
        AppState::RunOver => None,
    }
}

/// The ambience bed only plays during a run.
pub fn desired_ambience(state: AppState, floor_ambience: Option<SoundId>) -> Option<SoundId> {
    (state == AppState::InRun)
        .then_some(floor_ambience)
        .flatten()
}

/// Whether a boss phase change switches to the fury theme: when the boss enters its last phase.
pub fn is_last_phase(phase: u8, total: u8) -> bool {
    total > 1 && phase >= total
}

/// The loop a station plays.
pub fn station_loop(kind: StationKind) -> Option<SoundId> {
    STATION_LOOPS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, sound)| *sound)
}

// ---------------------------------------------------------------- effects

/// Who made a sound: decides between player, monster and generic sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Player,
    /// A monster, with its `MonsterDef::sounds` (`MonsterSounds::NONE` = generic sounds).
    Monster(MonsterSounds),
    /// Anything else with health (NPCs, training dummies...).
    Creature,
}

/// The footstep for a foot planted on `terrain`, where plain ground sounds like
/// `ground` (the biome's `BiomeDef::ground_footstep`).
pub fn footstep_for(terrain: Terrain, ground: Option<SoundId>) -> SoundId {
    if let Some((_, sound)) = FOOTSTEPS_BY_TERRAIN.iter().find(|(t, _)| *t == terrain) {
        return *sound;
    }
    ground.unwrap_or(FOOTSTEP_GROUND)
}

/// The sound of an attack starting: a monster's own attack sound (generic growl otherwise);
/// for players and others, a swing for melee or a cast for projectiles.
pub fn attack_sound(voice: Voice, style: Option<AttackStyle>) -> SoundId {
    match voice {
        Voice::Monster(sounds) => sounds.attack.unwrap_or(MONSTER_ATTACK),
        Voice::Player | Voice::Creature => match style {
            Some(AttackStyle::Projectile { .. }) => STAFF_ATTACK,
            _ => SWING,
        },
    }
}

/// The sound of damage landing, by kind. Thrown potions have none: the shatter
/// (`PotionShattered`) is heard once where the bottle breaks, however many it splashes.
pub fn hit_sound(kind: DamageKind) -> Option<SoundId> {
    match kind {
        DamageKind::Attack => Some(HIT_MELEE),
        DamageKind::Ability => Some(HIT_SPELL),
        DamageKind::Thrown => None,
        DamageKind::Status => Some(DAMAGE_TICK),
    }
}

/// The victim's own reaction to a hit, on top of `hit_sound`: players grunt, monsters only if
/// they have a hurt sound (a generic squeal on every hit gets tiring). Damage-over-time ticks
/// get no reaction.
pub fn hurt_sound(voice: Voice, kind: DamageKind) -> Option<SoundId> {
    if kind == DamageKind::Status {
        return None;
    }
    match voice {
        Voice::Player => Some(PLAYER_HURT),
        Voice::Monster(sounds) => sounds.hurt,
        Voice::Creature => None,
    }
}

pub fn death_sound(voice: Voice) -> SoundId {
    match voice {
        Voice::Player => PLAYER_DEATH,
        Voice::Monster(sounds) => sounds.death.unwrap_or(MONSTER_DEATH),
        Voice::Creature => MONSTER_DEATH,
    }
}

/// The sound of using up an item: drinking or throwing a potion, eating, using a tool.
/// Other kinds (keys, materials...) make no sound when consumed.
pub fn consumed_sound(kind: &ItemKind, thrown: bool) -> Option<SoundId> {
    match kind {
        ItemKind::Potion(_) if thrown => Some(POTION_THROW),
        ItemKind::Potion(_) => Some(POTION_DRINK),
        ItemKind::Food { .. } => Some(FOOD_EAT),
        ItemKind::Tool { .. } => Some(TOOL_USE),
        _ => None,
    }
}
