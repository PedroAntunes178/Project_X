//! Races: starting stats, a talent, and a body type. Owned by: player (task 1); races and
//! talents from task 29.
//!
//! Every race starts with the same stat total (50) and the same total talent bonus (+30% XP
//! spread over its stats), so races differ in shape, not in power. The numbers are a first
//! proposal (task 29): tune them after playing.
//!
//! Each race also dodges its own way (Shift, task 36): the avian dashes, the orc does a heavy
//! shoulder roll, human and tiefling roll. Immunity and cooldown are shared
//! (`core::difficulty`); distance and duration are the race's.

use bevy::prelude::*;

use crate::core::ids::{BodyId, RaceId};
use crate::core::difficulty::{DODGE_COOLDOWN_SECS, DODGE_IMMUNE_SECS};
use crate::core::races::{DodgeDef, DodgeKind, DodgeMove, RaceDef};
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

    // How each race dodges. First proposal: tune after the owner tries them in a fight.
    app.register_content(DodgeDef {
        race: HUMAN,
        dodge: ROLL,
    })
    .register_content(DodgeDef {
        race: TIEFLING,
        dodge: ROLL,
    })
    .register_content(DodgeDef {
        race: AVIAN,
        // Light and quick: farther and much faster than a roll.
        dodge: DodgeMove {
            kind: DodgeKind::Dash,
            distance: 4.0,
            duration_secs: 0.3,
            ..ROLL
        },
    })
    .register_content(DodgeDef {
        race: ORC,
        // Heavy: shorter and a bit slower, and a little longer to get up again.
        dodge: DodgeMove {
            distance: 2.5,
            duration_secs: 0.55,
            cooldown_secs: DODGE_COOLDOWN_SECS + 0.2,
            ..ROLL
        },
    });
}

/// The roll of humans and tieflings: 3 m in 0.45 s.
const ROLL: DodgeMove = DodgeMove {
    kind: DodgeKind::Roll,
    distance: 3.0,
    duration_secs: 0.45,
    cooldown_secs: DODGE_COOLDOWN_SECS,
    immune_secs: DODGE_IMMUNE_SECS,
};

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
    fn every_race_dodges_its_own_way() {
        let mut app = App::new();
        register(&mut app);
        let world = app.world();
        let dodges = world.resource::<Registry<DodgeDef>>();
        for race in world.resource::<Registry<RaceDef>>().iter() {
            let dodge = dodges.get(race.id).expect("every race has a dodge").dodge;
            assert_eq!(dodge.validate(), Ok(()), "{}", race.id);
            assert_eq!(dodge.immune_secs, DODGE_IMMUNE_SECS);
        }
        let kind = |race| dodges.get(race).unwrap().dodge.kind;
        assert_eq!(kind(AVIAN), DodgeKind::Dash);
        assert_eq!(kind(ORC), DodgeKind::Roll);
        assert_eq!(kind(HUMAN), DodgeKind::Roll);
        let orc = dodges.get(ORC).unwrap().dodge;
        let human = dodges.get(HUMAN).unwrap().dodge;
        assert!(orc.distance < human.distance && orc.duration_secs > human.duration_secs);
        // The human's roll is also the default for races without one.
        assert_eq!(human, DodgeMove::DEFAULT);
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
