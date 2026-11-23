//! Music and the floor's ambience bed: what should play is decided from the game state
//! (`rules::desired_music`), and every change crossfades.
//!
//! - `FloorGenerated`: the new floor's music and ambience (hub, city, boss or biome).
//! - `BossPhaseChanged` into the last phase: the fury theme.
//! - `RunEnded`: the victory/defeat sting; the run-over screen then fades the music out.
//! - Menus: the hub theme.

use bevy::prelude::*;

use super::api::PlaySound;
use super::playback::{Fade, SoundSpawner};
use super::rules;
use crate::content::sounds::{STING_DEFEAT, STING_VICTORY};
use crate::core::biomes::BiomeDef;
use crate::core::ids::SoundId;
use crate::core::messages::{FloorGenerated, RunEnded};
use crate::core::registry::Registry;
use crate::core::states::{AppState, RunState};
use crate::enemies::api::BossPhaseChanged;

/// One continuous track (music or the ambience bed) and the entity playing it.
#[derive(Debug, Default)]
pub struct Track {
    /// What plays now. `Some` even when the sound is a silent placeholder (`entity` is `None`
    /// then), so we don't try to start it again every frame.
    pub sound: Option<SoundId>,
    pub entity: Option<Entity>,
}

/// What the current floor wants to hear, and what is playing.
#[derive(Resource, Debug, Default)]
pub struct MusicDirector {
    pub floor_music: Option<SoundId>,
    pub floor_ambience: Option<SoundId>,
    /// A boss reached its last phase on this floor.
    pub fury: bool,
    pub music: Track,
    pub ambience: Track,
}

/// `FloorGenerated`: look up the floor in the tower plan and pick its music and ambience.
pub fn follow_floors(
    mut floors: MessageReader<FloorGenerated>,
    run: Option<Res<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    mut director: ResMut<MusicDirector>,
) {
    let Some(floor) = floors.read().last() else {
        return;
    };
    let Some(plan) = run.as_ref().and_then(|run| run.plan.floor(floor.depth)) else {
        return;
    };
    let biome = plan.biome.and_then(|id| biomes.get(id));
    director.floor_music = rules::music_for_floor(plan.kind, biome);
    director.floor_ambience = rules::ambience_for_floor(plan.kind, biome);
    director.fury = false;
}

pub fn follow_boss_phases(
    mut phases: MessageReader<BossPhaseChanged>,
    mut director: ResMut<MusicDirector>,
) {
    for change in phases.read() {
        if rules::is_last_phase(change.phase, change.total) {
            director.fury = true;
        }
    }
}

/// The run is over: play the sting. (The music fades out by itself once the game switches to
/// the run-over screen, see `rules::desired_music`.)
pub fn sting_on_run_end(mut ended: MessageReader<RunEnded>, mut sounds: MessageWriter<PlaySound>) {
    for end in ended.read() {
        let sting = if end.victory {
            STING_VICTORY
        } else {
            STING_DEFEAT
        };
        sounds.write(PlaySound {
            sound: sting,
            at: None,
        });
    }
}

/// Leaving a run forgets the floor (the next run starts with its own hub).
pub fn forget_floor(mut director: ResMut<MusicDirector>) {
    director.floor_music = None;
    director.floor_ambience = None;
    director.fury = false;
}

/// Crossfades music and ambience whenever what should play differs from what plays.
pub fn crossfade(
    state: Option<Res<State<AppState>>>,
    mut director: ResMut<MusicDirector>,
    mut spawner: SoundSpawner,
    mut fades: Query<&mut Fade>,
) {
    let state = state.map_or(AppState::MainMenu, |s| *s.get());
    let music = rules::desired_music(state, director.floor_music, director.fury);
    let ambience = rules::desired_ambience(state, director.floor_ambience);
    let director = &mut *director;
    switch(
        &mut director.music,
        music,
        rules::MUSIC_FADE_SECS,
        &mut spawner,
        &mut fades,
    );
    switch(
        &mut director.ambience,
        ambience,
        rules::AMBIENCE_FADE_SECS,
        &mut spawner,
        &mut fades,
    );
}

fn switch(
    track: &mut Track,
    wanted: Option<SoundId>,
    fade_secs: f32,
    spawner: &mut SoundSpawner,
    fades: &mut Query<&mut Fade>,
) {
    if track.sound == wanted {
        return;
    }
    if let Some(old) = track.entity.take()
        && let Ok(mut fade) = fades.get_mut(old)
    {
        fade.out(fade_secs);
    }
    track.sound = wanted;
    track.entity = wanted.and_then(|sound| spawner.spawn(sound, None, Some(fade_secs)));
}
