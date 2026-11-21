//! Profiles and the run save, and how they are laid out on disk.
//!
//! ```text
//! <save dir>/
//!     profiles.ron          which slot was used last
//!     leaderboard.ron       all profiles' finished runs
//!     profile_1/
//!         profile.ron       name + lifetime stats
//!         settings.ron      controls
//!         past_life.ron     last character's XP pool (absent before the first death)
//!         run.ron           run in progress (absent when there is none)
//!     profile_2/ ...
//!     profile_3/ ...
//! ```
//!
//! Each part is its own file on purpose: core types like `RunState` will change shape during
//! development, and when an old `run.ron` can no longer be read we only lose that run, not the
//! profile's name, settings or past life.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::components::Health;
use crate::core::items::{Equipment, Gold, Inventory};
use crate::core::settings::Settings;
use crate::core::skills::Skills;
use crate::core::states::RunState;
use crate::core::stats::Stats;
use crate::core::status::StatusEffects;

use super::files::{self, LoadError, SaveFile};
use super::past_life::PastLife;

/// Number of profile slots.
pub const PROFILE_SLOTS: usize = 3;

const INDEX_FILE: &str = "profiles.ron";
pub(crate) const LEADERBOARD_FILE: &str = "leaderboard.ron";
const INFO_FILE: &str = "profile.ron";
const SETTINGS_FILE: &str = "settings.ron";
const PAST_LIFE_FILE: &str = "past_life.ron";
const RUN_FILE: &str = "run.ron";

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

/// Contents of `profile.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileInfo {
    pub name: String,
    pub stats: ProfileStats,
}

impl SaveFile for ProfileInfo {
    const VERSION: u32 = 1;
}

// `Settings` is a core type, but `SaveFile` is ours, so Rust lets us implement it here.
impl SaveFile for Settings {
    const VERSION: u32 = 1;
}

/// Contents of `profiles.ron`: things about all profiles rather than one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfilesIndex {
    /// Slot selected last time, so the menu can preselect it.
    pub last_selected: Option<usize>,
}

impl SaveFile for ProfilesIndex {
    const VERSION: u32 = 1;
}

/// Contents of `run.ron`: everything needed to resume a run at the start of a floor.
///
/// The floor itself isn't saved: it is rebuilt from `run.seed` and `run.depth`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSave {
    pub run: RunState,
    /// One entry per player (only one until co-op exists).
    pub players: Vec<PlayerSnapshot>,
}

impl SaveFile for RunSave {
    const VERSION: u32 = 1;
}

/// The components of a player that matter between floors.
///
/// Each one is optional: if a module isn't built yet (or a component is missing for any
/// reason), we save and restore what exists instead of failing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerSnapshot {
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

/// Folder of a profile slot (`slot` counts from 0, folders from 1 to match what players see).
pub fn slot_dir(save_dir: &Path, slot: usize) -> PathBuf {
    save_dir.join(format!("profile_{}", slot + 1))
}

pub fn leaderboard_path(save_dir: &Path) -> PathBuf {
    save_dir.join(LEADERBOARD_FILE)
}

pub fn index_path(save_dir: &Path) -> PathBuf {
    save_dir.join(INDEX_FILE)
}

/// Reads one optional file of a profile. Unreadable files are reported and moved aside
/// (`*.broken`) so they don't get overwritten; the caller then uses a fallback.
fn read_part<T: SaveFile>(path: &Path, problems: &mut Vec<SaveProblem>) -> Option<T> {
    match files::read_optional(path) {
        Ok(value) => value,
        Err(error) => {
            problems.push(report_unreadable(path, &error));
            None
        }
    }
}

/// Builds the problem for an unreadable file and moves the file aside.
pub(crate) fn report_unreadable(path: &Path, error: &LoadError) -> SaveProblem {
    let message = match files::quarantine(path) {
        Ok(moved) => format!("{error} (kept as {})", moved.display()),
        Err(move_error) => format!("{error} (could not move it aside: {move_error})"),
    };
    SaveProblem::new(path, message)
}

/// Loads a slot. `None` if the slot is empty. Damaged files are reported in `problems` and
/// replaced by defaults, so one bad file never makes a whole profile disappear.
pub fn load_profile(save_dir: &Path, slot: usize, problems: &mut Vec<SaveProblem>) -> Option<Profile> {
    let dir = slot_dir(save_dir, slot);
    if !dir.is_dir() {
        return None;
    }
    let info_path = dir.join(INFO_FILE);
    let info = match files::read_optional::<ProfileInfo>(&info_path) {
        Ok(Some(info)) => info,
        // A folder without `profile.ron` is an empty slot (e.g. a delete was interrupted).
        Ok(None) => return None,
        // Damaged: keep the slot (its other files may be fine) under a placeholder name.
        Err(error) => {
            problems.push(report_unreadable(&info_path, &error));
            ProfileInfo {
                name: format!("Profile {} (recovered)", slot + 1),
                stats: ProfileStats::default(),
            }
        }
    };
    Some(Profile {
        name: info.name,
        stats: info.stats,
        settings: read_part(&dir.join(SETTINGS_FILE), problems).unwrap_or_default(),
        past_life: read_part(&dir.join(PAST_LIFE_FILE), problems),
        run: read_part(&dir.join(RUN_FILE), problems),
    })
}

/// Writes `profile.ron` (name and stats).
pub fn save_info(save_dir: &Path, slot: usize, profile: &Profile) -> io::Result<()> {
    let info = ProfileInfo {
        name: profile.name.clone(),
        stats: profile.stats,
    };
    files::write(&slot_dir(save_dir, slot).join(INFO_FILE), &info)
}

pub fn save_settings(save_dir: &Path, slot: usize, settings: &Settings) -> io::Result<()> {
    files::write(&slot_dir(save_dir, slot).join(SETTINGS_FILE), settings)
}

/// Writes `past_life.ron`, or deletes it for `None`.
pub fn save_past_life(save_dir: &Path, slot: usize, past_life: Option<&PastLife>) -> io::Result<()> {
    let path = slot_dir(save_dir, slot).join(PAST_LIFE_FILE);
    match past_life {
        Some(life) => files::write(&path, life),
        None => files::remove(&path),
    }
}

/// Writes `run.ron`, or deletes it for `None`.
pub fn save_run(save_dir: &Path, slot: usize, run: Option<&RunSave>) -> io::Result<()> {
    let path = slot_dir(save_dir, slot).join(RUN_FILE);
    match run {
        Some(run) => files::write(&path, run),
        None => files::remove(&path),
    }
}

/// Writes every file of a profile.
pub fn save_profile(save_dir: &Path, slot: usize, profile: &Profile) -> io::Result<()> {
    save_info(save_dir, slot, profile)?;
    save_settings(save_dir, slot, &profile.settings)?;
    save_past_life(save_dir, slot, profile.past_life.as_ref())?;
    save_run(save_dir, slot, profile.run.as_ref())
}

/// Deletes a profile's folder and everything in it.
pub fn delete_profile(save_dir: &Path, slot: usize) -> io::Result<()> {
    let dir = slot_dir(save_dir, slot);
    match std::fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    use bevy::prelude::*;

    use crate::core::ids::{AbilityId, CharacterId, ItemId, SkillId, StatusId};
    use crate::core::items::{InventorySlot, ItemInstance, PotionKnowledge};
    use crate::core::skills::SkillProgress;
    use crate::core::status::ActiveStatus;
    use crate::core::tower::TowerPlan;
    use crate::persistence::files::{TempDir, from_ron, to_ron};

    pub(crate) fn sample_player() -> PlayerSnapshot {
        let mut skills = Skills::default();
        skills.progress.insert(
            SkillId("foraging"),
            SkillProgress {
                level: 4,
                xp: 12.5,
            },
        );
        let mut stats = Stats::new([10, 11, 12, 13, 14]);
        stats.gear[0] = 3.0;
        PlayerSnapshot {
            health: Some(Health {
                current: 42.0,
                max: 80.0,
            }),
            stats: Some(stats),
            skills: Some(skills),
            inventory: Some(Inventory {
                slots: vec![
                    InventorySlot::Stack {
                        item: ItemId("healing_potion"),
                        amount: 3,
                    },
                    InventorySlot::Unique(ItemInstance {
                        bound_floor: Some(4),
                        ..ItemInstance::new(ItemId("iron_key"))
                    }),
                ],
            }),
            equipment: Some(Equipment {
                weapon: Some(ItemInstance::new(ItemId("sword"))),
                armor: None,
                backpack: None,
            }),
            gold: Some(Gold(77)),
            statuses: Some(StatusEffects {
                active: vec![ActiveStatus {
                    status: StatusId("well_fed"),
                    remaining_secs: 30.0,
                    potency: 1.0,
                    charges: None,
                }],
            }),
        }
    }

    pub(crate) fn sample_run() -> RunSave {
        let mut run = RunState::new(
            1234,
            CharacterId("wanderer"),
            TowerPlan::default(),
            PotionKnowledge::default(),
        );
        run.depth = 3;
        run.weapon = Some(ItemId("sword"));
        run.elapsed_secs = 321.5;
        run.known_abilities.insert(AbilityId("fireball"));
        run.potions.identified.insert(ItemId("healing_potion"));
        RunSave {
            run,
            players: vec![sample_player()],
        }
    }

    /// Most core types don't implement `PartialEq`, so compare the fields that matter.
    pub(crate) fn assert_same_player(a: &PlayerSnapshot, b: &PlayerSnapshot) {
        let health = |p: &PlayerSnapshot| p.health.map(|h| (h.current, h.max));
        assert_eq!(health(a), health(b));
        let stats = |p: &PlayerSnapshot| p.stats.as_ref().map(|s| (s.trained, s.gear, s.status));
        assert_eq!(stats(a), stats(b));
        let skills = |p: &PlayerSnapshot| -> Option<HashMap<SkillId, SkillProgress>> {
            p.skills.as_ref().map(|s| s.progress.clone())
        };
        assert_eq!(skills(a), skills(b));
        let inventory = |p: &PlayerSnapshot| p.inventory.as_ref().map(|i| i.slots.clone());
        assert_eq!(inventory(a), inventory(b));
        let equipment = |p: &PlayerSnapshot| {
            p.equipment
                .as_ref()
                .map(|e| (e.weapon.clone(), e.armor.clone(), e.backpack.clone()))
        };
        assert_eq!(equipment(a), equipment(b));
        assert_eq!(a.gold.map(|g| g.0), b.gold.map(|g| g.0));
        let statuses = |p: &PlayerSnapshot| {
            p.statuses.as_ref().map(|s| {
                s.active
                    .iter()
                    .map(|a| (a.status, a.remaining_secs, a.potency, a.charges))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(statuses(a), statuses(b));
    }

    pub(crate) fn assert_same_run(a: &RunSave, b: &RunSave) {
        let (x, y) = (&a.run, &b.run);
        assert_eq!(
            (x.seed, x.depth, x.character, x.weapon, x.elapsed_secs, x.last_city),
            (y.seed, y.depth, y.character, y.weapon, y.elapsed_secs, y.last_city)
        );
        assert_eq!(x.plan, y.plan);
        assert_eq!(x.potions.bottle_shapes, y.potions.bottle_shapes);
        assert_eq!(x.potions.identified, y.potions.identified);
        assert_eq!(x.known_abilities, y.known_abilities);
        assert_eq!(x.floor_memory, y.floor_memory);
        assert_eq!(a.players.len(), b.players.len());
        for (p, q) in a.players.iter().zip(&b.players) {
            assert_same_player(p, q);
        }
    }

    #[test]
    fn run_save_round_trip() {
        let save = sample_run();
        let text = to_ron(&save).unwrap();
        assert_same_run(&from_ron::<RunSave>(&text).unwrap(), &save);
    }

    #[test]
    fn empty_player_round_trip() {
        let text = to_ron(&RunSave {
            players: vec![PlayerSnapshot::default()],
            ..sample_run()
        })
        .unwrap();
        let back = from_ron::<RunSave>(&text).unwrap();
        assert!(back.players[0].health.is_none());
    }

    #[test]
    fn small_files_round_trip() {
        let info = ProfileInfo {
            name: "Ada".into(),
            stats: ProfileStats {
                runs: 4,
                victories: 1,
                best_depth: 10,
                play_secs: 4000.0,
            },
        };
        assert_eq!(from_ron::<ProfileInfo>(&to_ron(&info).unwrap()).unwrap(), info);

        let mut settings = Settings {
            move_button: MouseButton::Right,
            ..default()
        };
        settings.keys.map = KeyCode::KeyM;
        assert_eq!(from_ron::<Settings>(&to_ron(&settings).unwrap()).unwrap(), settings);

        let index = ProfilesIndex {
            last_selected: Some(2),
        };
        assert_eq!(from_ron::<ProfilesIndex>(&to_ron(&index).unwrap()).unwrap(), index);
    }

    #[test]
    fn profile_on_disk() {
        let dir = TempDir::new("profile_on_disk");
        let mut problems = Vec::new();
        assert!(load_profile(&dir.0, 0, &mut problems).is_none());

        let mut profile = Profile::new("Ada");
        profile.settings.move_button = MouseButton::Right;
        profile.run = Some(sample_run());
        save_profile(&dir.0, 1, &profile).unwrap();

        let loaded = load_profile(&dir.0, 1, &mut problems).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(loaded.name, "Ada");
        assert_eq!(loaded.settings.move_button, MouseButton::Right);
        assert!(loaded.past_life.is_none());
        assert_same_run(loaded.run.as_ref().unwrap(), profile.run.as_ref().unwrap());

        // Clearing the run deletes its file.
        save_run(&dir.0, 1, None).unwrap();
        assert!(load_profile(&dir.0, 1, &mut problems).unwrap().run.is_none());

        delete_profile(&dir.0, 1).unwrap();
        assert!(load_profile(&dir.0, 1, &mut problems).is_none());
    }

    #[test]
    fn damaged_parts_are_reported_not_fatal() {
        let dir = TempDir::new("profile_damaged");
        let mut profile = Profile::new("Ada");
        profile.run = Some(sample_run());
        save_profile(&dir.0, 0, &profile).unwrap();

        let slot = slot_dir(&dir.0, 0);
        std::fs::write(slot.join(RUN_FILE), "(version: 1, data: (oops))").unwrap();
        std::fs::write(slot.join(SETTINGS_FILE), "(version: 999, data: ())").unwrap();

        let mut problems = Vec::new();
        let loaded = load_profile(&dir.0, 0, &mut problems).unwrap();
        assert_eq!(loaded.name, "Ada");
        assert!(loaded.run.is_none());
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().any(|p| p.message.contains("newer version")));
        // The bad files were moved aside, not deleted.
        assert!(slot.join("run.ron.broken").exists());
        assert!(slot.join("settings.ron.broken").exists());

        // Loading again finds no problems: the defaults are used quietly.
        let mut again = Vec::new();
        load_profile(&dir.0, 0, &mut again).unwrap();
        assert!(again.is_empty());
    }
}
