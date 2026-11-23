//! The leaderboard table, shown as a main-menu screen and as an in-run window.

use bevy::prelude::*;

use crate::core::ids::ItemId;
use crate::core::items::ItemDef;
use crate::core::monsters::CharacterDef;
use crate::core::profiles::{Leaderboard, LeaderboardEntry};
use crate::core::registry::Registry;

use super::names::format_time;
use super::theme;
use super::widgets::Scrollable;

/// Column widths in pixels: rank, profile, result, depth, time, character, weapon, cause, seed.
const COLUMNS: [f32; 9] = [36.0, 120.0, 80.0, 56.0, 90.0, 110.0, 140.0, 210.0, 190.0];
const HEADERS: [&str; 9] = [
    "#",
    "Profile",
    "Result",
    "Floor",
    "Time",
    "Character",
    "Weapon",
    "Cause",
    "Seed",
];

/// Names used by the table rows (looked up once per table).
pub struct LeaderboardNames<'a> {
    pub characters: &'a Registry<CharacterDef>,
    pub items: &'a Registry<ItemDef>,
}

/// Spawns the table (a header row and a scrolling list of entries, best first).
pub fn spawn_leaderboard_table(
    parent: &mut ChildSpawnerCommands,
    leaderboard: &Leaderboard,
    names: &LeaderboardNames,
) {
    if leaderboard.entries.is_empty() {
        parent.spawn(theme::body(
            "No finished runs yet. Go and fall down the tower!",
        ));
        return;
    }
    parent.spawn(table_row(
        HEADERS.iter().map(|h| h.to_string()).collect(),
        theme::GOLD,
    ));
    parent
        .spawn((
            Scrollable,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                max_height: px(420),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|list| {
            for (rank, entry) in leaderboard.entries.iter().enumerate() {
                let color = if entry.victory {
                    theme::GOLD
                } else {
                    theme::TEXT
                };
                list.spawn(table_row(cells(rank, entry, names), color));
            }
        });
}

/// The text of each column for one entry.
fn cells(rank: usize, entry: &LeaderboardEntry, names: &LeaderboardNames) -> Vec<String> {
    let character = names
        .characters
        .get(entry.character)
        .map_or_else(|| entry.character.0.to_string(), |c| c.name.to_string());
    let weapon = entry
        .weapon
        .map_or_else(|| "-".to_string(), |w| weapon_name(w, names));
    vec![
        (rank + 1).to_string(),
        entry.profile.clone().unwrap_or_else(|| "-".into()),
        if entry.victory { "Victory" } else { "Died" }.into(),
        entry.depth.to_string(),
        format_time(entry.elapsed_secs),
        character,
        weapon,
        entry.cause.clone().unwrap_or_else(|| "-".into()),
        entry.seed.to_string(),
    ]
}

fn weapon_name(weapon: ItemId, names: &LeaderboardNames) -> String {
    names
        .items
        .get(weapon)
        .map_or_else(|| weapon.0.to_string(), |d| d.name.to_string())
}

fn table_row(cells: Vec<String>, color: Color) -> impl Bundle {
    (
        theme::row(0.0),
        Children::spawn(SpawnIter(cells.into_iter().zip(COLUMNS).map(
            move |(cell, width)| {
                (
                    theme::text(cell, 14.0, color),
                    Node {
                        width: px(width),
                        ..default()
                    },
                )
            },
        ))),
    )
}
