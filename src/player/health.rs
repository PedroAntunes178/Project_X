//! Max health follows effective Toughness.

use bevy::prelude::*;

use crate::core::components::{Health, Player};
use crate::core::stats::{Stat, Stats};

/// Max health before Toughness: `CharacterDef::max_health` of the player's character.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct BaseMaxHealth(pub f32);

/// `health` with its max set to `new_max`.
///
/// When max health grows, current health grows by the same amount (training Toughness or
/// putting on a Toughness amulet doesn't leave you "hurt"). When it shrinks, current health is
/// only cut down to the new max. The dead stay dead.
pub fn with_max_health(health: Health, new_max: f32) -> Health {
    if !new_max.is_finite() {
        return health;
    }
    let new_max = new_max.max(1.0);
    let mut current = health.current;
    if new_max > health.max && !health.is_dead() {
        current += new_max - health.max;
    }
    Health {
        current: current.min(new_max),
        max: new_max,
    }
}

/// Keeps `Health.max` in sync with effective Toughness (progression's `max_health` formula).
///
/// Runs in `Update` (bookkeeping, not time-based): equipping a Toughness item while the game is
/// frozen by the inventory window updates max health straight away.
pub(super) fn sync_max_health(
    mut players: Query<(&mut Health, &Stats, &BaseMaxHealth), With<Player>>,
) {
    for (mut health, stats, base) in &mut players {
        let toughness = stats.effective(Stat::Toughness);
        // Pure formula from progression: calling it directly is allowed (see CLAUDE.md).
        let new_max = crate::progression::api::max_health(base.0, toughness);
        let updated = with_max_health(*health, new_max);
        // Only write when something changed, so `Changed<Health>` stays meaningful for the UI.
        if updated.max != health.max || updated.current != health.current {
            *health = updated;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_max_heals_by_the_same_amount() {
        let hurt = Health {
            current: 50.0,
            max: 100.0,
        };
        let grown = with_max_health(hurt, 104.0);
        assert_eq!(grown.max, 104.0);
        assert_eq!(grown.current, 54.0);
    }

    #[test]
    fn shrinking_max_caps_current() {
        let full = Health::new(110.0);
        let shrunk = with_max_health(full, 104.0);
        assert_eq!(shrunk.current, 104.0);
        let hurt = Health {
            current: 30.0,
            max: 110.0,
        };
        assert_eq!(with_max_health(hurt, 104.0).current, 30.0);
    }

    #[test]
    fn the_dead_stay_dead() {
        let dead = Health {
            current: 0.0,
            max: 100.0,
        };
        assert_eq!(with_max_health(dead, 120.0).current, 0.0);
    }

    #[test]
    fn garbage_is_ignored() {
        let health = Health::new(100.0);
        assert_eq!(with_max_health(health, f32::NAN).max, 100.0);
    }
}
