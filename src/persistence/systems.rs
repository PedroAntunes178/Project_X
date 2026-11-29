//! The Bevy systems: load everything at startup, react to requests and game messages, write
//! files. Saving is rare (menu actions, floor entry, end of run) and the files are tiny, so
//! we simply write them on the main thread.

use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;

use crate::core::components::{Health, Player};
use crate::core::difficulty::revived_health;
use crate::core::items::{Equipment, Gold, Inventory};
use crate::core::messages::{FloorGenerated, RunEnded};
use crate::core::monsters::CharacterDef;
use crate::core::party::{Party, PartyMember, PlayerDevice, PlayerSlot, PlaysCharacter};
use crate::core::races::{RaceDef, starting_stats};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::settings::Settings;
use crate::core::skills::Skills;
use crate::core::states::{AppState, RunState};
use crate::core::stats::Stats;
use crate::core::status::StatusEffects;
use crate::progression::api::{PastLifeRecalled, take_from_pool};
use crate::world_gen::api::TravelRequested;

use super::api::{
    ContinueRunRequested, CreateProfileRequested, DeleteProfileRequested, Profiles, SaveProblems,
    SelectProfileRequested,
};
use super::files::{self, SaveDir};
use super::leaderboard::{Leaderboard, LeaderboardEntry};
use super::past_life::PastLife;
use super::profile::{
    self, PROFILE_SLOTS, PlayerSnapshot, Profile, ProfilesIndex, RunSave, SaveProblem,
};

/// Player data we save, read in one query. Every part is optional (see `PlayerSnapshot`).
///
/// `&'static` in a query type alias is just how Bevy spells "a reference into the world";
/// the real lifetime is filled in when the system runs.
pub(crate) type PlayerData = (
    Option<&'static Health>,
    Option<&'static Stats>,
    Option<&'static Skills>,
    Option<&'static Inventory>,
    Option<&'static Equipment>,
    Option<&'static Gold>,
    Option<&'static StatusEffects>,
    Option<&'static PlayerSlot>,
    Option<&'static PlaysCharacter>,
);

/// Players waiting to get their saved components back after "Continue".
///
/// Exists from the `ContinueRunRequested` until the player entities have been spawned (by the
/// `player` module, when the run starts) and restored. While it exists, floor saves are
/// skipped, so a freshly spawned default player can't overwrite the save.
#[derive(Resource, Debug)]
pub(crate) struct PendingRestore {
    players: Vec<PlayerSnapshot>,
    depth: u32,
}

impl SaveProblems {
    /// Logs a problem and remembers it for the UI.
    fn report(&mut self, problem: SaveProblem) {
        warn!("save problem: {problem}");
        self.0.push(problem);
    }

    /// Reports a failed write, if it failed.
    fn check_write(&mut self, path: &Path, result: io::Result<()>) {
        if let Err(error) = result {
            self.report(SaveProblem::new(path, format!("could not save: {error}")));
        }
    }
}

/// Startup: reads every profile, the leaderboard and the last selected slot from disk.
///
/// Runs in `PreStartup`, so other plugins' `Startup` systems (e.g. the menu) already see the
/// loaded `Profiles`.
pub(crate) fn load_everything(
    mut commands: Commands,
    save_dir: Res<SaveDir>,
    mut settings: ResMut<Settings>,
) {
    let dir = save_dir.path();
    info!("save directory: {}", dir.display());
    let mut problems = Vec::new();

    let mut profiles = Profiles::default();
    for slot in 0..PROFILE_SLOTS {
        profiles.slots[slot] = profile::load_profile(dir, slot, &mut problems);
    }

    let index_path = profile::index_path(dir);
    let index = match files::read_optional::<ProfilesIndex>(&index_path) {
        Ok(index) => index.unwrap_or_default(),
        Err(error) => {
            problems.push(profile::report_unreadable(&index_path, &error));
            ProfilesIndex::default()
        }
    };
    profiles.active = index
        .last_selected
        .filter(|&slot| profiles.get(slot).is_some());
    if let Some(active) = profiles.active_profile() {
        *settings = active.settings.clone();
    }

    let board_path = profile::leaderboard_path(dir);
    let mut leaderboard = match files::read_optional::<Leaderboard>(&board_path) {
        Ok(board) => board.unwrap_or_default(),
        Err(error) => {
            problems.push(profile::report_unreadable(&board_path, &error));
            Leaderboard::default()
        }
    };
    leaderboard.sort();

    for problem in &problems {
        warn!("save problem: {problem}");
    }
    commands.insert_resource(profiles);
    commands.insert_resource(leaderboard);
    commands.insert_resource(SaveProblems(problems));
}

/// Create / delete / select profile requests from the menu.
pub(crate) fn handle_profile_requests(
    mut creates: MessageReader<CreateProfileRequested>,
    mut deletes: MessageReader<DeleteProfileRequested>,
    mut selects: MessageReader<SelectProfileRequested>,
    save_dir: Res<SaveDir>,
    mut profiles: ResMut<Profiles>,
    mut settings: ResMut<Settings>,
    mut problems: ResMut<SaveProblems>,
) {
    let dir = save_dir.path();
    // Remember the old selection, to save `profiles.ron` only if it changed.
    let selected_before = profiles.active;

    for request in deletes.read() {
        let slot = request.slot;
        if slot >= PROFILE_SLOTS {
            continue;
        }
        let path = profile::slot_dir(dir, slot);
        match profile::delete_profile(dir, slot) {
            Ok(()) => {
                info!("deleted profile {}", slot + 1);
                profiles.slots[slot] = None;
                if profiles.active == Some(slot) {
                    profiles.active = None;
                }
            }
            Err(error) => problems.report(SaveProblem::new(
                &path,
                format!("could not delete: {error}"),
            )),
        }
    }

    for request in creates.read() {
        let slot = request.slot;
        let path = profile::slot_dir(dir, slot);
        if slot >= PROFILE_SLOTS {
            problems.report(SaveProblem::new(&path, "there is no such profile slot"));
            continue;
        }
        if profiles.slots[slot].is_some() {
            problems.report(SaveProblem::new(
                &path,
                "slot is taken; delete that profile first",
            ));
            continue;
        }
        let name = request.name.trim();
        let name = if name.is_empty() {
            format!("Profile {}", slot + 1)
        } else {
            name.to_string()
        };
        let new_profile = Profile::new(name);
        // A leftover folder (e.g. only `*.broken` files) must not leak into the new profile.
        let result = profile::delete_profile(dir, slot)
            .and_then(|()| profile::save_profile(dir, slot, &new_profile));
        match result {
            Ok(()) => {
                info!("created profile {} \"{}\"", slot + 1, new_profile.name);
                profiles.slots[slot] = Some(new_profile);
                profiles.active = Some(slot);
            }
            Err(error) => problems.report(SaveProblem::new(
                &path,
                format!("could not create: {error}"),
            )),
        }
    }

    for request in selects.read() {
        if profiles.get(request.slot).is_some() {
            profiles.active = Some(request.slot);
        } else {
            warn!("can't select profile slot {}: it is empty", request.slot);
        }
    }

    if profiles.active != selected_before {
        // Only write `Settings` when they differ: writing marks the resource as changed,
        // which would make `save_settings_on_change` rewrite the file for nothing.
        if let Some(active) = profiles.active_profile()
            && *settings != active.settings
        {
            *settings = active.settings.clone();
        }
        let index = ProfilesIndex {
            last_selected: profiles.active,
        };
        let path = profile::index_path(dir);
        problems.check_write(&path, files::write(&path, &index));
    }
}

/// When something changes `Res<Settings>` (the settings menu), save it to the active profile.
///
/// Runs only when the resource changed (`resource_changed` run condition), so it costs
/// nothing on other frames.
pub(crate) fn save_settings_on_change(
    settings: Res<Settings>,
    save_dir: Res<SaveDir>,
    mut profiles: ResMut<Profiles>,
    mut problems: ResMut<SaveProblems>,
) {
    let Some(slot) = profiles.active else {
        return;
    };
    let Some(active) = profiles.active_profile_mut() else {
        return;
    };
    if active.settings == *settings {
        return;
    }
    active.settings = settings.clone();
    let path = profile::slot_dir(save_dir.path(), slot);
    problems.check_write(
        &path,
        profile::save_settings(save_dir.path(), slot, &settings),
    );
}

/// "Continue": puts the saved run back and enters the run.
///
/// We insert `RunState` and `RunRng` ourselves. `core` only rolls a new run when entering
/// `CharacterSelect`, which "Continue" skips, so nothing overwrites them.
pub(crate) fn continue_run(
    mut requests: MessageReader<ContinueRunRequested>,
    mut commands: Commands,
    profiles: Res<Profiles>,
    mut party: ResMut<Party>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    // Several clicks in one frame still mean one "Continue".
    if requests.read().last().is_none() {
        return;
    }
    let Some(save) = profiles.active_profile().and_then(|p| p.run.as_ref()) else {
        warn!("Continue requested, but the active profile has no run in progress");
        return;
    };
    let run = save.run.clone();
    // The same players again. Alone: every device, as always. Co-op: the controllers may have
    // changed since, so each player takes the next device that presses a button
    // (`PlayerDevice::Unclaimed`, see `player::devices`).
    let device = if save.players.len() > 1 {
        PlayerDevice::Unclaimed
    } else {
        PlayerDevice::Any
    };
    party.members = save
        .players
        .iter()
        .map(|player| PartyMember {
            character: player.character.unwrap_or(run.character),
            device,
        })
        .collect();
    if party.members.is_empty() {
        *party = Party::solo(run.character);
    }
    info!(
        "continuing run (seed {}, floor {}, {:.0}s)",
        run.seed, run.depth, run.elapsed_secs
    );
    commands.insert_resource(RunRng::new(run.seed));
    commands.insert_resource(PendingRestore {
        players: save.players.clone(),
        depth: run.depth,
    });
    commands.insert_resource(run);
    next_state.set(AppState::InRun);
}

/// After "Continue", gives the players their saved components once they exist, then asks
/// for the saved floor.
///
/// Player *spawning* belongs to the `player` module; we wait for it, then overwrite the
/// components with saved ones. Inserting a component the entity already has replaces it.
pub(crate) fn restore_players(
    mut commands: Commands,
    pending: Res<PendingRestore>,
    players: Query<(Entity, Option<&PlayerSlot>), With<Player>>,
    mut travel: MessageWriter<TravelRequested>,
) {
    let mut found: Vec<(Option<PlayerSlot>, Entity)> = players
        .iter()
        .map(|(entity, slot)| (slot.copied(), entity))
        .collect();
    if found.is_empty() {
        return; // not spawned yet: try again next frame
    }
    // Same order as `snapshot_players`: by slot (Player 1 first).
    found.sort();
    let entities: Vec<Entity> = found.into_iter().map(|(_, entity)| entity).collect();
    if entities.len() != pending.players.len() {
        warn!(
            "restoring {} saved player(s) onto {} player entities",
            pending.players.len(),
            entities.len()
        );
    }
    for (entity, saved) in entities.into_iter().zip(&pending.players) {
        let mut player = commands.entity(entity);
        // `insert` takes ownership, so we clone each saved component.
        if let Some(mut c) = saved.health {
            // A co-op player saved while down gets back up on the saved floor (like taking
            // the stairs), instead of dying a second time when the run loads.
            if c.is_dead() {
                c.current = revived_health(c.max);
            }
            player.insert(c);
        }
        if let Some(c) = &saved.stats {
            player.insert(c.clone());
        }
        if let Some(c) = &saved.skills {
            player.insert(c.clone());
        }
        if let Some(c) = &saved.inventory {
            player.insert(c.clone());
        }
        if let Some(c) = &saved.equipment {
            player.insert(c.clone());
        }
        if let Some(c) = saved.gold {
            player.insert(c);
        }
        if let Some(c) = &saved.statuses {
            player.insert(c.clone());
        }
    }
    travel.write(TravelRequested {
        depth: pending.depth,
    });
    commands.remove_resource::<PendingRestore>();
}

/// Copies the saved components of every player, in a stable order.
pub(crate) fn snapshot_players(
    players: &Query<(Entity, PlayerData), With<Player>>,
) -> Vec<PlayerSnapshot> {
    let mut found: Vec<_> = players.iter().collect();
    // Slot order (Player 1 first), the order `restore_players` gives them back in.
    found.sort_by_key(|(entity, data)| (data.7.copied(), *entity));
    found
        .into_iter()
        .map(
            |(_, (health, stats, skills, inventory, equipment, gold, statuses, _, character))| {
                PlayerSnapshot {
                    character: character.map(|c| c.0),
                    health: health.copied(),
                    stats: stats.cloned(),
                    skills: skills.cloned(),
                    inventory: inventory.cloned(),
                    equipment: equipment.cloned(),
                    gold: gold.copied(),
                    statuses: statuses.cloned(),
                }
            },
        )
        .collect()
}

/// Saves the run every time a floor is entered (`FloorGenerated`).
pub(crate) fn save_on_floor_entry(
    mut floors: MessageReader<FloorGenerated>,
    run: Option<Res<RunState>>,
    pending: Option<Res<PendingRestore>>,
    players: Query<(Entity, PlayerData), With<Player>>,
    save_dir: Res<SaveDir>,
    mut profiles: ResMut<Profiles>,
    mut problems: ResMut<SaveProblems>,
) {
    // Only the newest floor matters if several arrive in one frame.
    let Some(floor) = floors.read().last().copied() else {
        return;
    };
    if pending.is_some() {
        debug!(
            "floor {} generated while restoring a save; not saving yet",
            floor.depth
        );
        return;
    }
    let Some(run) = run else {
        return;
    };
    let Some(slot) = profiles.active else {
        debug!("no profile selected; floor {} not saved", floor.depth);
        return;
    };
    let mut run = run.clone();
    if run.depth != floor.depth {
        warn!(
            "FloorGenerated says floor {} but RunState says {}; saving floor {}",
            floor.depth, run.depth, floor.depth
        );
        run.depth = floor.depth;
    }
    let save = RunSave {
        run,
        players: snapshot_players(&players),
    };
    let path = profile::slot_dir(save_dir.path(), slot);
    match profile::save_run(save_dir.path(), slot, Some(&save)) {
        Ok(()) => {
            info!("saved run on floor {} to profile {}", floor.depth, slot + 1);
            if let Some(active) = profiles.active_profile_mut() {
                active.run = Some(save);
            }
        }
        Err(error) => problems.report(SaveProblem::new(
            &path,
            format!("could not save run: {error}"),
        )),
    }
}

/// A Past Knowledge Orb was used: take what it gave back out of the active profile's past-life
/// pool and save `past_life.ron` right away, so the pool can't be refilled by quitting (or by
/// starting a new run without dying) and orbs can't be farmed.
///
/// Runs in `FixedUpdate` right after `ProgressionSystems`, so the next orb (even one used in
/// the next fixed tick of the same frame) already sees the smaller pool.
pub(crate) fn shrink_past_life_pool(
    mut recalled: MessageReader<PastLifeRecalled>,
    save_dir: Res<SaveDir>,
    mut profiles: ResMut<Profiles>,
    mut problems: ResMut<SaveProblems>,
) {
    if recalled.is_empty() {
        return;
    }
    let Some(slot) = profiles.active else {
        recalled.clear();
        return;
    };
    let Some(life) = profiles
        .active_profile_mut()
        .and_then(|p| p.past_life.as_mut())
    else {
        recalled.clear();
        return;
    };
    // One joint pool in co-op: whoever used the orb, it shrinks the same pool.
    for recall in recalled.read() {
        take_from_pool(life, recall.what, recall.amount);
    }
    let dir = save_dir.path();
    let result = profile::save_past_life(dir, slot, Some(&*life));
    problems.check_write(&profile::slot_dir(dir, slot), result);
}

/// End of a run: leaderboard entry, profile stats, past life, and the run save is deleted.
///
/// Runs in `PostUpdate`: the run's players are despawned when `AppState::InRun` is left, which
/// happens at the *start* of a later frame, so they still exist here even if the game moves to
/// `RunOver` in the same frame as `RunEnded`. If they're gone anyway, the last floor save is used.
// A system's arguments are the data it uses; many of them is normal, so we silence clippy.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_run_end(
    mut ended: MessageReader<RunEnded>,
    run: Option<Res<RunState>>,
    players: Query<(Entity, PlayerData), With<Player>>,
    characters: Res<Registry<CharacterDef>>,
    races: Res<Registry<RaceDef>>,
    save_dir: Res<SaveDir>,
    mut profiles: ResMut<Profiles>,
    mut leaderboard: ResMut<Leaderboard>,
    mut problems: ResMut<SaveProblems>,
) {
    let Some(end) = ended.read().last().cloned() else {
        return;
    };
    let Some(run) = run else {
        warn!("RunEnded without a RunState; nothing recorded");
        return;
    };
    let dir = save_dir.path();
    // Live players if they still exist, else the last floor save.
    let live = snapshot_players(&players);
    let saved = profiles
        .active_profile()
        .and_then(|p| p.run.as_ref())
        .map(|s| s.players.clone());
    let players = if live.is_empty() {
        saved.unwrap_or_default()
    } else {
        live
    };
    let character_of = |player: &PlayerSnapshot| player.character.unwrap_or(run.character);
    let party: Vec<_> = if players.len() > 1 {
        players.iter().map(character_of).collect()
    } else {
        Vec::new()
    };

    // Leaderboard (all profiles, even with no profile selected).
    let entry = LeaderboardEntry {
        profile: profiles.active_profile().map(|p| p.name.clone()),
        victory: end.victory,
        depth: end.depth,
        elapsed_secs: end.elapsed_secs,
        seed: run.seed,
        character: run.character,
        party,
        weapon: run.weapon,
        cause: end.cause.clone(),
        ended_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    match leaderboard.add(entry) {
        Some(rank) => info!(
            "run ended on floor {}: leaderboard rank {}",
            end.depth,
            rank + 1
        ),
        None => info!("run ended on floor {}: not in the top entries", end.depth),
    }
    let board_path = profile::leaderboard_path(dir);
    problems.check_write(&board_path, files::write(&board_path, &*leaderboard));

    // The active profile: stats, past life, no more run to continue.
    let Some(slot) = profiles.active else {
        return;
    };
    let Some(active) = profiles.active_profile_mut() else {
        return;
    };
    active.stats.runs += 1;
    active.stats.victories += u32::from(end.victory);
    active.stats.best_depth = active.stats.best_depth.max(end.depth);
    active.stats.play_secs += end.elapsed_secs;

    // The past life is one joint pool: every player's skills and stats added together (in
    // co-op any player's orb draws from it), each measured from their own character's
    // starting stats. It is remembered as Player 1's character.
    // Victory also ends this character's life, so it is remembered the same way as a death.
    let mut life = PastLife {
        character: run.character,
        depth_reached: end.depth,
        skill_xp: default(),
        remaining: default(),
        stat_xp: default(),
        stat_remaining: default(),
    };
    for player in players {
        let character = character_of(&player);
        let starting_stats = starting_stats(&characters, &races, character).unwrap_or([0; 5]);
        life.merge(&PastLife::from_character(
            character,
            end.depth,
            &player.skills.unwrap_or_default(),
            &player.stats.unwrap_or_default(),
            starting_stats,
        ));
    }
    active.past_life = Some(life);
    active.run = None;

    let slot_path = profile::slot_dir(dir, slot);
    let profile = &*active;
    let result = profile::save_info(dir, slot, profile)
        .and_then(|()| profile::save_past_life(dir, slot, profile.past_life.as_ref()))
        .and_then(|()| profile::save_run(dir, slot, None));
    problems.check_write(&slot_path, result);
}
