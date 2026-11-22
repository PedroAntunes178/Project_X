//! Moving while enemies are near trains Agility (a little).

use bevy::prelude::*;

use crate::core::components::{Faction, Health, Level, Player, Velocity};
use crate::core::difficulty::xp_scale;
use crate::core::messages::StatXpGained;
use crate::core::stats::Stat;

/// Enemies closer than this (meters) count as "near".
pub const ENEMY_NEAR_RADIUS: f32 = 8.0;
/// Meters walked near enemies per Agility XP grant.
pub const METERS_PER_AGILITY_GRANT: f32 = 2.0;
/// Agility XP per grant (before `xp_scale`). At Agility 10 a point needs 6 XP, so roughly
/// 120 m of moving around in fights per point: small on purpose.
pub const AGILITY_XP_PER_GRANT: f32 = 0.1;
/// Slower than this (m/s) doesn't count as moving.
const MIN_TRAINING_SPEED: f32 = 0.1;

/// Meters walked near enemies that haven't been turned into XP yet.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct AgilityTraining {
    pub meters: f32,
}

/// Adds `distance` meters and returns how many XP grants that completes.
pub fn add_training_distance(training: &mut AgilityTraining, distance: f32) -> u32 {
    if !distance.is_finite() || distance <= 0.0 {
        return 0;
    }
    training.meters += distance;
    let grants = (training.meters / METERS_PER_AGILITY_GRANT).floor();
    training.meters -= grants * METERS_PER_AGILITY_GRANT;
    grants as u32
}

/// Sends `StatXpGained` (Agility) for players walking near hostile creatures. The nearest enemy
/// is the XP source, so progression's diminishing returns stop you from farming one enemy.
#[allow(clippy::type_complexity)]
pub(super) fn train_agility_near_enemies(
    time: Res<Time>,
    mut players: Query<
        (
            Entity,
            &Transform,
            &Velocity,
            &mut AgilityTraining,
            Option<&Level>,
        ),
        With<Player>,
    >,
    enemies: Query<(
        Entity,
        &Transform,
        &Faction,
        Option<&Level>,
        Option<&Health>,
    )>,
    mut xp: MessageWriter<StatXpGained>,
) {
    let dt = time.delta_secs();
    for (player, transform, velocity, mut training, level) in &mut players {
        let speed = Vec2::new(velocity.0.x, velocity.0.z).length();
        if speed < MIN_TRAINING_SPEED {
            continue;
        }
        let position = transform.translation;
        let nearest = enemies
            .iter()
            .filter(|(_, _, faction, _, health)| {
                **faction == Faction::Hostile && health.is_none_or(|h| !h.is_dead())
            })
            .map(|(entity, t, _, level, _)| (entity, t.translation.distance(position), level))
            .filter(|(_, distance, _)| *distance <= ENEMY_NEAR_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((enemy, _, enemy_level)) = nearest else {
            continue;
        };
        let grants = add_training_distance(&mut training, speed * dt);
        if grants == 0 {
            continue;
        }
        let scale = xp_scale(enemy_level.map_or(1, |l| l.0), level.map_or(1, |l| l.0));
        xp.write(StatXpGained {
            entity: player,
            stat: Stat::Agility,
            amount: AGILITY_XP_PER_GRANT * grants as f32 * scale,
            source: Some(enemy),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_turns_into_grants() {
        let mut training = AgilityTraining::default();
        assert_eq!(add_training_distance(&mut training, 1.5), 0);
        assert_eq!(add_training_distance(&mut training, 1.0), 1);
        assert!((training.meters - 0.5).abs() < 1e-5);
        assert_eq!(add_training_distance(&mut training, 4.0), 2);
        assert_eq!(add_training_distance(&mut training, f32::NAN), 0);
    }
}
