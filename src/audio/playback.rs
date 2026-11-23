//! Turning a `SoundId` into something you hear, and keeping it at the right volume.
//!
//! ## How Bevy plays a sound
//! You spawn an entity with `AudioPlayer(handle)` and `PlaybackSettings` (once/loop, volume,
//! speed, spatial). When the file has loaded, Bevy starts it and inserts an **audio sink** on
//! that entity: `AudioSink` (flat) or `SpatialAudioSink` (3D). The sink is the remote control
//! of the playing sound: `set_volume`, `pause`, `play`... Changing `PlaybackSettings` afterwards
//! does nothing, so live volume changes go through the sink (`apply_mix`). Despawning the
//! entity stops the sound; `PlaybackMode::Despawn` despawns it when the sound ends.
//!
//! ## What this module adds
//! Every sound it starts also gets a `PlayingSound` (which sound, its category) and, for music
//! and loops, a `Fade`. Each frame `apply_mix` sets every sink's volume from the definition,
//! the player's sliders, the fade and pause ducking (`rules::mixed_volume`), so moving a
//! slider is heard immediately, and pauses or resumes effects with the game.

use std::collections::{HashMap, HashSet};

use bevy::asset::UntypedAssetId;
use bevy::audio::{AudioSinkPlayback, PlaybackMode, SpatialScale, Volume};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::api::PlaySound;
use super::pcm::PcmSound;
use super::rules;
use crate::core::audio::{SoundCategory, SoundDef};
use crate::core::ids::SoundId;
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::states::PauseState;

/// The random generator for cosmetic choices (which variation, pitch).
///
/// Deliberately *not* `RunRng`: it is seeded from the operating system, so playing sounds can
/// never change what a seed generates (`CLAUDE.md`, cosmetic randomness). Same type of
/// generator as the run uses, just a different, unpredictable seed.
#[derive(Resource)]
pub struct CosmeticRng(pub ChaCha8Rng);

impl Default for CosmeticRng {
    fn default() -> Self {
        Self(ChaCha8Rng::from_rng(&mut rand::rng()))
    }
}

/// A loaded (or loading) sound file. `.wav` files use our own `PcmSound` (see `pcm.rs`);
/// anything else (`.ogg`) goes through Bevy's own `AudioSource`.
#[derive(Debug, Clone)]
pub enum SoundHandle {
    Pcm(Handle<PcmSound>),
    Encoded(Handle<AudioSource>),
}

impl SoundHandle {
    pub fn id(&self) -> UntypedAssetId {
        match self {
            SoundHandle::Pcm(h) => h.id().untyped(),
            SoundHandle::Encoded(h) => h.id().untyped(),
        }
    }
}

/// Handles to every sound file, loaded once at startup and kept here.
///
/// An asset handle works like a reference count: Bevy unloads an asset when its last *strong*
/// handle is dropped. Keeping one here means a footstep is decoded once, not on every step, and
/// is ready the moment it's needed.
#[derive(Resource, Default)]
pub struct SoundLibrary {
    handles: HashMap<&'static str, SoundHandle>,
    /// Sounds already reported as silent, unknown or broken (each is logged only once).
    warned: HashSet<SoundId>,
    /// When each sound last started (real seconds), for `rules::may_start`.
    last_started: HashMap<SoundId, f64>,
}

impl SoundLibrary {
    /// The handle for `path`, loading it the first time.
    pub fn handle(&mut self, path: &'static str, assets: &AssetServer) -> SoundHandle {
        self.handles
            .entry(path)
            .or_insert_with(|| {
                if path.ends_with(".wav") {
                    SoundHandle::Pcm(assets.load(path))
                } else {
                    SoundHandle::Encoded(assets.load(path))
                }
            })
            .clone()
    }

    /// Logs `message` the first time it's called for `sound`; afterwards stays quiet.
    pub fn warn_once(&mut self, sound: SoundId, message: impl FnOnce() -> String) {
        if self.warned.insert(sound) {
            warn!("{}", message());
        }
    }
}

/// Marks an entity this module plays a sound on.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlayingSound {
    pub sound: SoundId,
    pub category: SoundCategory,
    /// `SoundDef::volume`.
    pub base_volume: f32,
    pub looping: bool,
    /// Real time (seconds since startup) when it was spawned.
    pub spawned_at: f64,
}

/// A volume ramp for music and loops. `level` moves towards `target` (`0.0..=1.0`) at
/// `1 / secs` per second of real time.
#[derive(Component, Debug, Clone, Copy)]
pub struct Fade {
    pub level: f32,
    pub target: f32,
    pub secs: f32,
    /// Despawn the entity (stopping the sound) once it has faded to silence.
    pub despawn_when_silent: bool,
}

impl Fade {
    pub fn fade_in(secs: f32) -> Self {
        Self {
            level: 0.0,
            target: 1.0,
            secs,
            despawn_when_silent: false,
        }
    }

    /// Fade to silence, then despawn.
    pub fn out(&mut self, secs: f32) {
        self.target = 0.0;
        self.secs = secs;
        self.despawn_when_silent = true;
    }
}

/// The current pause state, or `None` outside a run (the sub-state doesn't exist then).
pub fn current_pause(state: Option<Res<State<PauseState>>>) -> Option<PauseState> {
    state.map(|s| *s.get())
}

/// Everything needed to start a sound, bundled as one system parameter.
///
/// `#[derive(SystemParam)]` lets a struct of resources and queries be used as a single system
/// argument, so every system that starts sounds shares this code.
#[derive(SystemParam)]
pub struct SoundSpawner<'w, 's> {
    commands: Commands<'w, 's>,
    defs: Res<'w, Registry<SoundDef>>,
    library: ResMut<'w, SoundLibrary>,
    assets: Res<'w, AssetServer>,
    rng: ResMut<'w, CosmeticRng>,
    settings: Option<Res<'w, Settings>>,
    pause: Option<Res<'w, State<PauseState>>>,
    time: Res<'w, Time<Real>>,
}

impl SoundSpawner<'_, '_> {
    /// The definition of `sound`, or `None` (logged once) if it doesn't exist or has no files.
    pub fn playable(&mut self, sound: SoundId) -> Option<&SoundDef> {
        let Some(def) = self.defs.get(sound) else {
            self.library
                .warn_once(sound, || format!("unknown sound {sound}: not registered"));
            return None;
        };
        if def.files.is_empty() {
            // A silent placeholder: fine during development, never an error.
            if self.library.warned.insert(sound) {
                info!("sound {sound} has no files yet: it stays silent");
            }
            return None;
        }
        Some(def)
    }

    /// Starts `sound`. `at` places 3D sounds in the world (ignored for flat ones; a 3D sound
    /// without a position plays flat). `fade_in` starts loops silent and ramps them up.
    /// Returns the entity, or `None` if nothing plays (unknown, silent or broken sound).
    pub fn spawn(
        &mut self,
        sound: SoundId,
        at: Option<Vec3>,
        fade_in: Option<f32>,
    ) -> Option<Entity> {
        let def = self.playable(sound)?.clone();
        let (index, speed) =
            rules::pick_variation(def.files.len(), def.pitch_variation, &mut self.rng.0);
        let path = def.files[index];
        let handle = self.library.handle(path, &self.assets);
        if self.assets.load_state(handle.id()).is_failed() {
            self.library.warn_once(sound, || {
                format!("sound {sound}: {path} failed to load; skipping it")
            });
            return None;
        }

        let settings = self.settings.as_ref().map(|s| s.audio).unwrap_or_default();
        let pause = self.pause.as_deref().map(|s| *s.get());
        let fade = fade_in.map(Fade::fade_in);
        let volume = rules::mixed_volume(
            def.volume,
            &settings,
            def.category,
            fade.map_or(1.0, |f| f.level),
            rules::duck(def.category, pause),
        );
        let spatial = def.spatial && at.is_some();
        let mut playback = PlaybackSettings {
            mode: if def.looping {
                PlaybackMode::Loop
            } else {
                PlaybackMode::Despawn
            },
            volume: Volume::Linear(volume),
            speed,
            paused: rules::paused_in(def.category, pause),
            spatial,
            ..PlaybackSettings::ONCE
        };
        if spatial {
            // Bevy fades 3D sounds with 1 / distance² (full volume within 1 unit). Scaling
            // positions by 1 / FULL_VOLUME_RADIUS makes "1 unit" mean FULL_VOLUME_RADIUS metres.
            playback.spatial_scale = Some(SpatialScale::new(1.0 / rules::FULL_VOLUME_RADIUS));
        }

        let mut entity = self.commands.spawn((
            Name::new(format!("Sound {sound}")),
            PlayingSound {
                sound,
                category: def.category,
                base_volume: def.volume,
                looping: def.looping,
                spawned_at: self.time.elapsed_secs_f64(),
            },
            playback,
            Transform::from_translation(at.unwrap_or_default()),
        ));
        match handle {
            SoundHandle::Pcm(h) => entity.insert(AudioPlayer(h)),
            SoundHandle::Encoded(h) => entity.insert(AudioPlayer(h)),
        };
        if let Some(fade) = fade {
            entity.insert(fade);
        }
        let id = entity.id();
        self.library
            .last_started
            .insert(sound, self.time.elapsed_secs_f64());
        Some(id)
    }

    /// Seconds since `sound` last started, if it ever did.
    fn secs_since_last(&self, sound: SoundId) -> Option<f32> {
        self.library
            .last_started
            .get(&sound)
            .map(|t| (self.time.elapsed_secs_f64() - t) as f32)
    }
}

/// Loads every sound file of every definition at startup (see `SoundLibrary`).
pub fn preload_sounds(
    defs: Res<Registry<SoundDef>>,
    assets: Res<AssetServer>,
    mut library: ResMut<SoundLibrary>,
) {
    for def in defs.iter() {
        for &path in def.files {
            library.handle(path, &assets);
        }
    }
}

/// Plays every `PlaySound` request (from other modules, and from this module's own reactions
/// in `reactions.rs`, which turn gameplay facts into `PlaySound`).
pub fn play_requested_sounds(
    mut requests: MessageReader<PlaySound>,
    mut spawner: SoundSpawner,
    playing: Query<&PlayingSound>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
) {
    if requests.is_empty() {
        return;
    }
    // How many copies of each sound play now, counting the ones started this frame.
    let mut copies: HashMap<SoundId, usize> = HashMap::new();
    for sound in &playing {
        *copies.entry(sound.sound).or_default() += 1;
    }
    let ear = listener.iter().next().map(GlobalTransform::translation);

    for request in requests.read() {
        let Some(def) = spawner.playable(request.sound) else {
            continue;
        };
        let spatial = def.spatial;
        // Far away 3D one-shots would be inaudible: skip them.
        if let (true, Some(at), Some(ear)) = (spatial, request.at, ear)
            && !rules::audible(at.distance(ear))
        {
            continue;
        }
        let count = copies.entry(request.sound).or_default();
        if !rules::may_start(*count, spawner.secs_since_last(request.sound)) {
            continue;
        }
        if spawner.spawn(request.sound, request.at, None).is_some() {
            *count += 1;
        }
    }
}

/// Moves every `Fade` towards its target, in real time (so fades also run while the game is
/// paused, when virtual time stands still), and despawns sounds that faded out.
///
/// This is a linear ramp on purpose: `core::motion::SecondOrder` is for smoothing *motion*;
/// a crossfade should take a known, fixed time.
pub fn advance_fades(
    time: Res<Time<Real>>,
    mut commands: Commands,
    mut fades: Query<(Entity, &mut Fade)>,
) {
    let dt = time.delta_secs();
    for (entity, mut fade) in &mut fades {
        let step = if fade.secs > 0.0 { dt / fade.secs } else { 1.0 };
        let target = fade.target;
        fade.level = if fade.level < target {
            (fade.level + step).min(target)
        } else {
            (fade.level - step).max(target)
        };
        if fade.despawn_when_silent && fade.level <= 0.0 {
            commands.entity(entity).try_despawn();
        }
    }
}

/// A playing sound with its fade, and whichever of the two kinds of sink Bevy gave it.
type PlayingSinks = (
    &'static PlayingSound,
    Option<&'static Fade>,
    AnyOf<(&'static mut AudioSink, &'static mut SpatialAudioSink)>,
);

/// Applies the mix to every playing sound: volume (definition × sliders × fade × ducking), and
/// pauses or resumes effects with the game (see `rules::paused_in`).
pub fn apply_mix(
    settings: Option<Res<Settings>>,
    pause: Option<Res<State<PauseState>>>,
    mut sinks: Query<PlayingSinks>,
) {
    let audio = settings.map(|s| s.audio).unwrap_or_default();
    let pause = current_pause(pause);
    for (sound, fade, (flat, spatial)) in &mut sinks {
        let volume = Volume::Linear(rules::mixed_volume(
            sound.base_volume,
            &audio,
            sound.category,
            fade.map_or(1.0, |f| f.level),
            rules::duck(sound.category, pause),
        ));
        let paused = rules::paused_in(sound.category, pause);
        // `AnyOf` gives whichever of the two sinks the entity has; both implement the same
        // `AudioSinkPlayback` trait, so the same code drives either.
        if let Some(mut sink) = flat {
            mix_sink(&mut *sink, volume, paused);
        }
        if let Some(mut sink) = spatial {
            mix_sink(&mut *sink, volume, paused);
        }
    }
}

fn mix_sink(sink: &mut impl AudioSinkPlayback, volume: Volume, paused: bool) {
    if sink.volume() != volume {
        sink.set_volume(volume);
    }
    if paused && !sink.is_paused() {
        sink.pause();
    } else if !paused && sink.is_paused() {
        sink.play();
    }
}

/// A sound entity and its file, of either kind.
type WaitingSound = (
    Entity,
    &'static PlayingSound,
    Option<&'static AudioPlayer<PcmSound>>,
    Option<&'static AudioPlayer<AudioSource>>,
);

/// Removes sounds that will never play: their file failed to load, or (one-shots) they still
/// haven't started after `START_TIMEOUT_SECS` (e.g. no audio device). Without this they'd stay
/// forever and count against `MAX_COPIES`.
pub fn drop_stuck_sounds(
    time: Res<Time<Real>>,
    assets: Res<AssetServer>,
    mut library: ResMut<SoundLibrary>,
    mut commands: Commands,
    waiting: Query<WaitingSound, (Without<AudioSink>, Without<SpatialAudioSink>)>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, sound, pcm, encoded) in &waiting {
        let asset = pcm
            .map(|p| p.0.id().untyped())
            .or_else(|| encoded.map(|e| e.0.id().untyped()));
        let failed = asset.is_some_and(|id| assets.load_state(id).is_failed());
        let timed_out =
            !sound.looping && (now - sound.spawned_at) as f32 > rules::START_TIMEOUT_SECS;
        if failed {
            let path = asset.and_then(|id| assets.get_path(id));
            library.warn_once(sound.sound, || {
                format!(
                    "sound {}: {path:?} failed to load; skipping it",
                    sound.sound
                )
            });
        }
        if failed || timed_out {
            commands.entity(entity).try_despawn();
        }
    }
}
