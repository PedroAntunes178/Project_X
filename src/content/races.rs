//! Races: starting stats, a talent, and a body type. Owned by: player (task 1); races and
//! talents from task 29.
//!
//! Every race starts with the same stat total (50) and the same total talent bonus (+30% XP
//! spread over its stats), so races differ in shape, not in power. The numbers are a first
//! proposal (task 29): tune them after playing.

use bevy::prelude::*;

use crate::core::ids::{BodyId, RaceId};
use crate::core::races::RaceDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;
use crate::core::stats::Stat;

pub const HUMAN: RaceId = RaceId("human");
pub const AVIAN: RaceId = RaceId("avian");
pub const TIEFLING: RaceId = RaceId("tiefling");
pub const ORC: RaceId = RaceId("orc");

/// The KayKit `Rig_Medium` body every playable race has today: all four characters are about
/// the same size, so one look per armor fits them all (`content::appearances`).
pub const MEDIUM: BodyId = BodyId("medium");

pub fn register(app: &mut App) {
    // Stats are in `Stat::ALL` order: Strength, Toughness, Agility, Dexterity, Magic.
    app.register_content(RaceDef {
        id: HUMAN,
        name: "Human",
        rig: RigTemplate::Skinned,
        body: MEDIUM,
        // The all-rounder: no weak spot, grows evenly.
        starting_stats: [10, 10, 10, 10, 10],
        talent: &[
            (Stat::Strength, 1.06),
            (Stat::Toughness, 1.06),
            (Stat::Agility, 1.06),
            (Stat::Dexterity, 1.06),
            (Stat::Magic, 1.06),
        ],
    })
    .register_content(RaceDef {
        id: AVIAN,
        name: "Avian",
        rig: RigTemplate::Skinned,
        body: MEDIUM,
        // Fast and precise, fragile.
        starting_stats: [8, 6, 16, 12, 8],
        talent: &[(Stat::Agility, 1.15), (Stat::Dexterity, 1.15)],
    })
    .register_content(RaceDef {
        id: TIEFLING,
        name: "Tiefling",
        rig: RigTemplate::Skinned,
        body: MEDIUM,
        // The natural caster, good with thrown potions.
        starting_stats: [8, 8, 10, 8, 16],
        talent: &[(Stat::Magic, 1.15), (Stat::Dexterity, 1.15)],
    })
    .register_content(RaceDef {
        id: ORC,
        name: "Orc",
        rig: RigTemplate::Skinned,
        body: MEDIUM,
        // Hits hard, takes hits, carries more, slow.
        starting_stats: [16, 14, 6, 7, 7],
        talent: &[(Stat::Strength, 1.15), (Stat::Toughness, 1.15)],
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::registry::Registry;

    fn races() -> Registry<RaceDef> {
        let mut app = App::new();
        app.init_resource::<Registry<RaceDef>>();
        register(&mut app);
        app.world_mut()
            .remove_resource::<Registry<RaceDef>>()
            .unwrap()
    }

    #[test]
    fn starting_stats_per_race() {
        let races = races();
        let stats = |race| races.get(race).unwrap().starting_stats;
        assert_eq!(stats(HUMAN), [10, 10, 10, 10, 10]);
        assert_eq!(stats(AVIAN), [8, 6, 16, 12, 8]);
        assert_eq!(stats(TIEFLING), [8, 8, 10, 8, 16]);
        assert_eq!(stats(ORC), [16, 14, 6, 7, 7]);
    }

    #[test]
    fn races_differ_in_shape_not_in_power() {
        for race in races().iter() {
            let total: u32 = race.starting_stats.iter().sum();
            assert_eq!(total, 50, "{}: stat total", race.id);
            let bonus: f32 = race.talent.iter().map(|(_, m)| m - 1.0).sum();
            assert!(
                (bonus - 0.3).abs() < 1e-4,
                "{}: talent bonus {bonus}",
                race.id
            );
            assert_eq!(race.validate(), Ok(()));
        }
    }
}
