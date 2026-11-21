//! Local leaderboard, shared by all profiles on this computer.
//!
//! Ranking: victories first, then the deepest floor, then the fastest time.

use std::cmp::Ordering;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::core::ids::{CharacterId, ItemId};

use super::files::SaveFile;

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

impl SaveFile for Leaderboard {
    const VERSION: u32 = 1;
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

#[cfg(test)]
pub(crate) fn sample_entry(victory: bool, depth: u32, elapsed_secs: f32) -> LeaderboardEntry {
    LeaderboardEntry {
        profile: Some("Tester".into()),
        victory,
        depth,
        elapsed_secs,
        seed: 42,
        character: CharacterId("wanderer"),
        weapon: Some(ItemId("sword")),
        cause: (!victory).then(|| "Slain by a test".to_string()),
        ended_at: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::files::{from_ron, to_ron};

    fn summary(board: &Leaderboard) -> Vec<(bool, u32, f32)> {
        board
            .entries
            .iter()
            .map(|e| (e.victory, e.depth, e.elapsed_secs))
            .collect()
    }

    #[test]
    fn victories_then_depth_then_time() {
        let mut board = Leaderboard::default();
        board.add(sample_entry(false, 5, 100.0));
        board.add(sample_entry(false, 8, 900.0));
        board.add(sample_entry(true, 10, 2000.0));
        board.add(sample_entry(false, 8, 300.0));
        board.add(sample_entry(true, 10, 1500.0));
        board.add(sample_entry(false, 2, 10.0));
        assert_eq!(
            summary(&board),
            vec![
                (true, 10, 1500.0),
                (true, 10, 2000.0),
                (false, 8, 300.0),
                (false, 8, 900.0),
                (false, 5, 100.0),
                (false, 2, 10.0),
            ]
        );
    }

    #[test]
    fn add_returns_rank_and_trims() {
        let mut board = Leaderboard::default();
        for depth in 0..MAX_LEADERBOARD_ENTRIES as u32 {
            board.add(sample_entry(false, depth + 10, 0.0));
        }
        assert_eq!(board.add(sample_entry(true, 1, 0.0)), Some(0));
        assert_eq!(board.entries.len(), MAX_LEADERBOARD_ENTRIES);
        // Worse than everything on a full board: doesn't make it.
        assert_eq!(board.add(sample_entry(false, 0, 0.0)), None);
        assert_eq!(board.entries.len(), MAX_LEADERBOARD_ENTRIES);
    }

    #[test]
    fn sort_matches_add() {
        let mut board = Leaderboard {
            entries: vec![
                sample_entry(false, 3, 5.0),
                sample_entry(true, 1, 5.0),
                sample_entry(false, 3, 1.0),
            ],
        };
        board.sort();
        assert_eq!(
            summary(&board),
            vec![(true, 1, 5.0), (false, 3, 1.0), (false, 3, 5.0)]
        );
    }

    #[test]
    fn round_trip() {
        let mut board = Leaderboard::default();
        board.add(sample_entry(true, 10, 1234.5));
        board.add(sample_entry(false, 4, 99.0));
        let text = to_ron(&board).unwrap();
        assert_eq!(from_ron::<Leaderboard>(&text).unwrap(), board);
    }
}
