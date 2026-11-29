//! Local leaderboard, shared by all profiles on this computer.
//!
//! Ranking: victories first, then the deepest floor, then the fastest time.

pub use crate::core::profiles::{Leaderboard, LeaderboardEntry, MAX_LEADERBOARD_ENTRIES};

use super::files::SaveFile;
#[cfg(test)]
use crate::core::ids::{CharacterId, ItemId};

impl SaveFile for Leaderboard {
    const VERSION: u32 = 1;
}

#[cfg(test)]
pub(crate) fn sample_entry(victory: bool, depth: u32, elapsed_secs: f32) -> LeaderboardEntry {
    LeaderboardEntry {
        profile: Some("Tester".into()),
        victory,
        depth,
        elapsed_secs,
        seed: 42,
        party: Vec::new(),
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
