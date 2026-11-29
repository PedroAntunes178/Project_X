//! Profiles, run saves, the past-life record and the leaderboard: the *data* the `persistence`
//! module stores on disk.
//!
//! The data lives in `core` because several modules read it (the UI shows profiles and the
//! leaderboard, `world_gen` restores a saved run). The requests that change it
//! (`SelectProfileRequested`...) are in `persistence::api`, and reading and writing files stays
//! in `persistence`.
//!
//! ```ignore
//! fn profile_menu(profiles: Res<Profiles>, mut select: MessageWriter<SelectProfileRequested>) {
//!     for (slot, profile) in profiles.iter() {
//!         match profile {
//!             Some(p) => info!("{slot}: {} (best depth {})", p.name, p.stats.best_depth),
//!             None => info!("{slot}: empty"),
//!         }
//!     }
//!     select.write(SelectProfileRequested { slot: 0 });
//! }
//! ```

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::components::Health;
use super::difficulty::PAST_LIFE_POOL_FRACTION;
use super::ids::{CharacterId, ItemId, SkillId};
use super::items::{Equipment, Gold, Inventory};
use super::settings::Settings;
use super::skills::{Skills, xp_to_next_level};
use super::states::RunState;
use super::stats::{Stat, Stats, stat_xp_to_next_point};
use super::status::StatusEffects;

// ---------------------------------------------------------------- profiles

/// Number of profile slots.
pub const PROFILE_SLOTS: usize = 3;

/// One player profile, fully loaded in memory.
#[derive(Debug, Clone)]
pub struct Profile {
    pub name: String,
    pub stats: ProfileStats,
    pub settings: Settings,
    /// Last character's XP pool for Past Knowledge Orbs. `None` until the first death.
    pub past_life: Option<PastLife>,
    /// The run to resume with "Continue". `None` when there is none.
    pub run: Option<RunSave>,
}

impl Profile {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            stats: ProfileStats::default(),
            settings: Settings::default(),
            past_life: None,
            run: None,
        }
    }
}

/// Lifetime numbers of a profile, shown on the profile slot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileStats {
    /// Finished runs (deaths + victories).
    pub runs: u32,
    pub victories: u32,
    pub best_depth: u32,
    /// Total time in finished runs, in seconds (excluding pauses).
    pub play_secs: f32,
}

/// Contents of `run.ron`: everything needed to resume a run at the start of a floor.
///
/// The floor itself isn't saved: it is rebuilt from `run.seed` and `run.depth`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSave {
    pub run: RunState,
    /// One entry per player, in slot order (Player 1 first).
    pub players: Vec<PlayerSnapshot>,
}

/// The components of a player that matter between floors.
///
/// Each one is optional: if a module isn't built yet (or a component is missing for any
/// reason), we save and restore what exists instead of failing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    /// The character this player plays (local co-op: each player has their own). `None` in
    /// saves from before co-op: then it is `RunState::character`.
    #[serde(default)]
    pub character: Option<CharacterId>,
    pub health: Option<Health>,
    pub stats: Option<Stats>,
    pub skills: Option<Skills>,
    pub inventory: Option<Inventory>,
    pub equipment: Option<Equipment>,
    pub gold: Option<Gold>,
    pub statuses: Option<StatusEffects>,
}

/// A file that couldn't be read or written. Shown to the player and logged; never a crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveProblem {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for SaveProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl SaveProblem {
    pub fn new(path: &Path, message: impl fmt::Display) -> Self {
        Self {
            path: path.to_owned(),
            message: message.to_string(),
        }
    }
}

/// The three profile slots, loaded from disk at startup.
///
/// Read-only for other modules: change profiles with the request messages, so the files on
/// disk always match what is in memory.
#[derive(Resource, Debug, Default)]
pub struct Profiles {
    /// `None` = empty slot.
    pub slots: [Option<Profile>; PROFILE_SLOTS],
    /// The selected profile: its settings are in `Res<Settings>`, runs are saved to it.
    pub active: Option<usize>,
}

impl Profiles {
    pub fn get(&self, slot: usize) -> Option<&Profile> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    /// All slots in order, with their index: `(0, Some(profile)), (1, None), ...`.
    pub fn iter(&self) -> impl Iterator<Item = (usize, Option<&Profile>)> {
        self.slots.iter().map(Option::as_ref).enumerate()
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.active.and_then(|slot| self.get(slot))
    }

    pub(crate) fn active_profile_mut(&mut self) -> Option<&mut Profile> {
        let slot = self.active?;
        self.slots.get_mut(slot).and_then(Option::as_mut)
    }

    /// True if the selected profile has a run to resume (show "Continue").
    pub fn can_continue(&self) -> bool {
        self.active_profile().is_some_and(|p| p.run.is_some())
    }

    /// The selected profile's past life (for Past Knowledge Orbs, Phase 2).
    pub fn active_past_life(&self) -> Option<&PastLife> {
        self.active_profile().and_then(|p| p.past_life.as_ref())
    }

    /// First empty slot, if any.
    pub fn first_empty_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }
}

/// Files that couldn't be read or written since the game started, oldest first.
///
/// The UI can show these ("Your run save was made by an older version and couldn't be loaded")
/// and then clear the list. They are also logged as warnings/errors.
#[derive(Resource, Debug, Default)]
pub struct SaveProblems(pub Vec<SaveProblem>);

// ---------------------------------------------------------------- past life

/// The most recent life of a profile (replaces the previous one on every death or victory).
///
/// In co-op it is one **joint pool**: the XP of every player of the last run added together
/// (see [`PastLife::merge`]). Any player's orb draws from it, whoever earned the XP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastLife {
    pub character: CharacterId,
    pub depth_reached: u32,
    /// Pool size per skill: `PAST_LIFE_POOL_FRACTION` (90%) of the XP the past life earned in
    /// it. Never changes.
    pub skill_xp: HashMap<SkillId, f32>,
    /// XP still available to recover per skill.
    pub remaining: HashMap<SkillId, f32>,
    /// Pool size per stat (90% of the stat XP earned, never changes).
    pub stat_xp: HashMap<Stat, f32>,
    /// Stat XP still available to recover.
    pub stat_remaining: HashMap<Stat, f32>,
}

impl PastLife {
    /// Builds the record from a character's final skills and stats.
    ///
    /// `starting_stats` are the values the character began the run with
    /// (`RaceDef::starting_stats` of its race): only what was trained *above* them counts as earned.
    /// Skills and stats with no XP earned are left out of the maps. The pools hold
    /// `PAST_LIFE_POOL_FRACTION` of what was earned, see there why.
    pub fn from_character(
        character: CharacterId,
        depth_reached: u32,
        skills: &Skills,
        stats: &Stats,
        starting_stats: [u32; 5],
    ) -> Self {
        let skill_xp: HashMap<SkillId, f32> = skills
            .progress
            .iter()
            .map(|(&skill, progress)| {
                let earned = total_skill_xp(progress.level, progress.xp);
                (skill, earned * PAST_LIFE_POOL_FRACTION)
            })
            .filter(|(_, xp)| *xp > 0.0)
            .collect();

        let stat_xp: HashMap<Stat, f32> = Stat::ALL
            .iter()
            .map(|&stat| {
                let progress = stats.trained[stat.index()];
                let earned =
                    total_stat_xp(starting_stats[stat.index()], progress.value, progress.xp);
                (stat, earned * PAST_LIFE_POOL_FRACTION)
            })
            .filter(|(_, xp)| *xp > 0.0)
            .collect();

        Self {
            character,
            depth_reached,
            // At death nothing has been recovered yet: the pools start full.
            remaining: skill_xp.clone(),
            stat_remaining: stat_xp.clone(),
            skill_xp,
            stat_xp,
        }
    }

    /// Adds another player's life to this one: the joint pool of a co-op run. Pools and what is
    /// left are summed per skill and stat; the depth is the deepest either reached.
    pub fn merge(&mut self, other: &PastLife) {
        fn add<K: Copy + Eq + std::hash::Hash>(into: &mut HashMap<K, f32>, from: &HashMap<K, f32>) {
            for (&key, &xp) in from {
                *into.entry(key).or_default() += xp;
            }
        }
        self.depth_reached = self.depth_reached.max(other.depth_reached);
        add(&mut self.skill_xp, &other.skill_xp);
        add(&mut self.remaining, &other.remaining);
        add(&mut self.stat_xp, &other.stat_xp);
        add(&mut self.stat_remaining, &other.stat_remaining);
    }

    /// True if there is nothing left for orbs to give.
    pub fn is_exhausted(&self) -> bool {
        self.remaining.values().all(|&xp| xp <= 0.0)
            && self.stat_remaining.values().all(|&xp| xp <= 0.0)
    }
}

/// Total XP spent to reach `level` (skills start at level 1) plus the leftover `xp`.
pub fn total_skill_xp(level: u32, xp: f32) -> f32 {
    let spent: f32 = (1..level.max(1)).map(xp_to_next_level).sum();
    spent + xp.max(0.0)
}

/// Total stat XP spent going from `start` to `value`, plus the leftover `xp`.
/// A stat below its starting value (shouldn't happen) counts as nothing earned.
pub fn total_stat_xp(start: u32, value: u32, xp: f32) -> f32 {
    let spent: f32 = (start..value).map(stat_xp_to_next_point).sum();
    spent + xp.max(0.0)
}

// ---------------------------------------------------------------- leaderboard

/// How many entries we keep. Older, worse runs fall off the bottom.
pub const MAX_LEADERBOARD_ENTRIES: usize = 100;

/// One finished run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    /// Name of the profile that played it (`None` if no profile was selected, e.g. dev runs
    /// started with `SKIP_MENU=1`).
    pub profile: Option<String>,
    pub victory: bool,
    /// Deepest floor reached.
    pub depth: u32,
    /// Run time in seconds, excluding pauses.
    pub elapsed_secs: f32,
    /// Replay the same tower with `SEED=<seed> cargo run`.
    pub seed: u64,
    pub character: CharacterId,
    /// Local co-op: every player's character, Player 1 first (empty in single-player and in
    /// entries from before co-op).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub party: Vec<CharacterId>,
    pub weapon: Option<ItemId>,
    /// e.g. "Slain by Stone Warden". `None` on victory.
    pub cause: Option<String>,
    /// When the run ended, in seconds since 1970 (UTC). 0 if the clock was unavailable.
    pub ended_at: u64,
}

impl LeaderboardEntry {
    /// Leaderboard order: `Less` means `self` ranks higher.
    pub fn rank_cmp(&self, other: &Self) -> Ordering {
        // `true > false`, so comparing `other` to `self` puts victories first.
        other
            .victory
            .cmp(&self.victory)
            .then(other.depth.cmp(&self.depth))
            // `total_cmp` gives floats a total order (no panics on NaN).
            .then(self.elapsed_secs.total_cmp(&other.elapsed_secs))
    }
}

/// All entries, best first. Read it for the leaderboard screen; the plugin adds entries on
/// `RunEnded` and saves the file.
#[derive(Resource, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Leaderboard {
    pub entries: Vec<LeaderboardEntry>,
}

impl Leaderboard {
    /// Adds an entry, keeps the list sorted and trims it to `MAX_LEADERBOARD_ENTRIES`.
    /// Returns the entry's rank (0 = first), or `None` if it didn't make the list.
    pub fn add(&mut self, entry: LeaderboardEntry) -> Option<usize> {
        // Insert after every entry that ranks higher or equal (ties: older run stays ahead).
        let rank = self
            .entries
            .partition_point(|e| e.rank_cmp(&entry) != Ordering::Greater);
        self.entries.insert(rank, entry);
        self.entries.truncate(MAX_LEADERBOARD_ENTRIES);
        (rank < MAX_LEADERBOARD_ENTRIES).then_some(rank)
    }

    /// Re-sorts the entries (used after loading, in case the file was edited by hand).
    pub fn sort(&mut self) {
        // `sort_by` is stable: equal entries keep their order.
        self.entries.sort_by(LeaderboardEntry::rank_cmp);
    }
}
