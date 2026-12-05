//! Past Knowledge Orbs: using one gives back part of the past life's XP
//! (see `docs/design/progression.md`).
//!
//! ```text
//! effects: orb used ──> RecallPastLifeRequested ──> recall_past_life ──> SkillXpGained / StatXpGained
//!                                                                    └─> PastLifeRecalled ──> persistence (shrinks and saves the pool)
//!                                                                                         └─> ui (toast)
//! ```
//!
//! The pool lives in the active profile (`Profiles`, a `core` resource). Progression only
//! *reads* it: `persistence` owns the profiles and takes the recovered XP out of the pool (and
//! saves it) when it reads `PastLifeRecalled`, so what is on disk always matches what is in
//! memory. That happens later in the same fixed tick, so the next orb sees the smaller pool.
//!
//! **Co-op:** the past life is one joint pool (every player of the last run added together, see
//! `PastLife::merge`), and any player's orb draws from it, whoever earned the XP.
//!
//! **Never a gain:** the pool holds only 90% of what the life earned
//! (`difficulty::PAST_LIFE_POOL_FRACTION`), and orb stat XP ignores race talents, so dying on
//! purpose to farm orbs always loses XP.

use bevy::prelude::*;
use rand::{Rng, RngExt};

use crate::core::components::Race;
use crate::core::messages::{RecallPastLifeRequested, SkillXpGained, StatXpGained};
use crate::core::profiles::{PastLife, Profiles};
use crate::core::races::RaceDef;
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::stats::Stat;

use super::api::{PastLifeRecalled, Recalled, talent_multiplier};

/// An orb gives back between these fractions of the skill's (or stat's) *original* total XP,
/// never more than what is left in its pool.
pub const RECALL_MIN_FRACTION: f32 = 0.15;
pub const RECALL_MAX_FRACTION: f32 = 0.25;

/// Everything in the pool with XP left, with its weight (the past life's original total, so
/// what it trained most comes back most often), in a fixed order.
///
/// The order matters: `HashMap` iterates in a random order, and the weighted pick must see the
/// same list every time for the same seed to give the same result. Skills first (sorted by
/// id), then stats (in `Stat::ALL` order).
fn candidates(life: &PastLife) -> Vec<(Recalled, f32)> {
    let mut skills: Vec<_> = life
        .remaining
        .iter()
        .filter(|(_, left)| **left > 0.0)
        .map(|(&skill, _)| (skill, life.skill_xp.get(&skill).copied().unwrap_or(0.0)))
        .collect();
    skills.sort_by_key(|(skill, _)| *skill);

    let stats = Stat::ALL.iter().filter_map(|&stat| {
        let left = life.stat_remaining.get(&stat).copied().unwrap_or(0.0);
        let total = life.stat_xp.get(&stat).copied().unwrap_or(0.0);
        (left > 0.0).then_some((Recalled::Stat(stat), total))
    });

    skills
        .into_iter()
        .map(|(skill, total)| (Recalled::Skill(skill), total))
        .chain(stats)
        .filter(|(_, weight)| weight.is_finite() && *weight > 0.0)
        .collect()
}

/// XP still in the pool for `what`.
pub fn remaining(life: &PastLife, what: Recalled) -> f32 {
    match what {
        Recalled::Skill(skill) => life.remaining.get(&skill).copied().unwrap_or(0.0),
        Recalled::Stat(stat) => life.stat_remaining.get(&stat).copied().unwrap_or(0.0),
    }
}

/// The past life's original total XP for `what` (the pool's size, never changes).
fn original(life: &PastLife, what: Recalled) -> f32 {
    match what {
        Recalled::Skill(skill) => life.skill_xp.get(&skill).copied().unwrap_or(0.0),
        Recalled::Stat(stat) => life.stat_xp.get(&stat).copied().unwrap_or(0.0),
    }
}

/// Takes `amount` out of `what`'s pool (never below zero). `persistence` calls this when it
/// reads `PastLifeRecalled`; `recall_past_life` also uses it on its own copy, so two orbs used
/// in the same tick don't both draw from the full pool.
pub fn take_from_pool(life: &mut PastLife, what: Recalled, amount: f32) {
    let left = match what {
        Recalled::Skill(skill) => life.remaining.get_mut(&skill),
        Recalled::Stat(stat) => life.stat_remaining.get_mut(&stat),
    };
    if let Some(left) = left {
        *left = (*left - amount.max(0.0)).max(0.0);
    }
}

/// One orb's draw from `life`: which skill or stat, and how much XP. A pure function (the
/// randomness comes in as an argument), so it is easy to test.
///
/// Picks among the skills and stats with XP left, weighted by how much the past life trained
/// them, then rolls 15–25% of that one's original total, capped at what is left.
/// `None` if the whole pool is empty.
///
/// Order of the random draws (keep it stable): the pick, then the fraction.
pub fn roll_recall(life: &PastLife, rng: &mut impl Rng) -> Option<(Recalled, f32)> {
    let candidates = candidates(life);
    let total: f32 = candidates.iter().map(|(_, weight)| weight).sum();
    if candidates.is_empty() || total <= 0.0 {
        return None;
    }

    // Weighted pick: a random point along the summed weights, then find whose stretch it is in.
    let mut point = rng.random_range(0.0..total);
    let mut picked = candidates[candidates.len() - 1].0;
    for &(what, weight) in &candidates {
        if point < weight {
            picked = what;
            break;
        }
        point -= weight;
    }

    let fraction = rng.random_range(RECALL_MIN_FRACTION..=RECALL_MAX_FRACTION);
    let amount = (original(life, picked) * fraction).min(remaining(life, picked));
    (amount > 0.0).then_some((picked, amount))
}

/// The label of the `RunRng` stream for the next orb.
///
/// `fork` gives the same stream every time for the same label, so each orb needs its own. The
/// label is built from what is left in the pool: it changes with every orb used, it is the same
/// for the same seed and the same pool (also after "Continue"), and needs no counter to save.
fn orb_stream_label(life: &PastLife) -> String {
    let left: f32 = life
        .remaining
        .values()
        .chain(life.stat_remaining.values())
        .sum();
    format!("past_life_orb_{left:.0}")
}

/// `RecallPastLifeRequested` (an orb was used): grants XP from the active profile's past life.
///
/// `effects` already refuses the orb (and keeps it) when there is nothing left to recall, so an
/// empty pool here only happens when several orbs are used in the same tick for the last XP.
#[allow(clippy::too_many_arguments)] // A Bevy system: each argument is one thing it needs.
pub(super) fn recall_past_life(
    mut requests: MessageReader<RecallPastLifeRequested>,
    profiles: Option<Res<Profiles>>,
    run_rng: Option<Res<RunRng>>,
    mut skill_xp: MessageWriter<SkillXpGained>,
    mut stat_xp: MessageWriter<StatXpGained>,
    mut recalled: MessageWriter<PastLifeRecalled>,
    (player_races, races): (Query<&Race>, Option<Res<Registry<RaceDef>>>),
) {
    if requests.is_empty() {
        return;
    }
    // A copy of the pool: the real one shrinks only when persistence reads `PastLifeRecalled`
    // (after this system), so we take this tick's draws out of the copy as we go.
    let mut life = profiles
        .as_deref()
        .and_then(Profiles::active_past_life)
        .cloned();

    for request in requests.read() {
        let (Some(life), Some(run_rng)) = (life.as_mut(), run_rng.as_deref()) else {
            info!("{}: no past life to remember", request.entity);
            continue;
        };
        let mut rng = run_rng.fork(&orb_stream_label(life));
        let Some((what, amount)) = roll_recall(life, &mut rng) else {
            info!("{}: the past life has nothing left to give", request.entity);
            continue;
        };
        take_from_pool(life, what, amount);

        let entity = request.entity;
        // `source: None`: the amount is already decided, so no diminishing returns.
        match what {
            Recalled::Skill(skill) => {
                skill_xp.write(SkillXpGained {
                    entity,
                    skill,
                    amount,
                    source: None,
                });
            }
            Recalled::Stat(stat) => {
                // `apply_stat_xp` multiplies stat XP by the race's talent (×1.15). Divide it
                // out here, so the player gets exactly what left the pool: otherwise dying on
                // purpose and recovering a talented stat would *gain* XP (see
                // `difficulty::PAST_LIFE_POOL_FRACTION`).
                let talent = player_races
                    .get(entity)
                    .ok()
                    .and_then(|race| races.as_deref()?.get(race.0))
                    .map_or(1.0, |race| talent_multiplier(race, stat));
                stat_xp.write(StatXpGained {
                    entity,
                    stat,
                    amount: amount / talent,
                    source: None,
                });
            }
        }
        info!("{entity} remembers {amount:.0} XP of {what:?} from a past life");
        recalled.write(PastLifeRecalled {
            entity,
            what,
            amount,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::core::ids::{CharacterId, SkillId};

    const FORAGING: SkillId = SkillId("foraging");
    const SWORD: SkillId = SkillId("sword");

    fn life() -> PastLife {
        let skill_xp = HashMap::from([(FORAGING, 1000.0), (SWORD, 100.0)]);
        let stat_xp = HashMap::from([(Stat::Strength, 400.0)]);
        PastLife {
            character: CharacterId("wanderer"),
            depth_reached: 7,
            remaining: skill_xp.clone(),
            stat_remaining: stat_xp.clone(),
            skill_xp,
            stat_xp,
        }
    }

    #[test]
    fn a_draw_is_15_to_25_percent_of_the_original_total() {
        let life = life();
        let rng = RunRng::new(1);
        for i in 0..200 {
            let (what, amount) = roll_recall(&life, &mut rng.fork(&i.to_string())).unwrap();
            let fraction = amount / original(&life, what);
            assert!(
                (0.15..=0.25 + 1e-6).contains(&fraction),
                "{what:?}: {fraction}"
            );
        }
    }

    #[test]
    fn what_was_trained_most_comes_back_most_often() {
        let life = life();
        let rng = RunRng::new(2);
        let mut counts: HashMap<Recalled, u32> = HashMap::new();
        for i in 0..1000 {
            let (what, _) = roll_recall(&life, &mut rng.fork(&i.to_string())).unwrap();
            *counts.entry(what).or_default() += 1;
        }
        let count = |what| counts.get(&what).copied().unwrap_or(0);
        // Weights 1000 : 400 : 100.
        assert!(count(Recalled::Skill(FORAGING)) > count(Recalled::Stat(Stat::Strength)));
        assert!(count(Recalled::Stat(Stat::Strength)) > count(Recalled::Skill(SWORD)));
        assert!(count(Recalled::Skill(SWORD)) > 0);
    }

    #[test]
    fn the_pool_shrinks_and_runs_out() {
        let mut life = life();
        let total_before: f32 = 1000.0 + 100.0 + 400.0;
        let rng = RunRng::new(3);
        let mut recovered = 0.0;
        let mut orbs = 0;
        while let Some((what, amount)) = roll_recall(&life, &mut rng.fork(&orb_stream_label(&life)))
        {
            // Never more than what is left.
            assert!(amount <= remaining(&life, what) + 1e-3);
            take_from_pool(&mut life, what, amount);
            recovered += amount;
            orbs += 1;
            assert!(orbs < 100, "the pool never runs out");
        }
        assert!(life.is_exhausted());
        assert!((recovered - total_before).abs() < 1e-2, "{recovered}");
        // At most 25% per orb, so at least 4 orbs per skill or stat.
        assert!(orbs >= 12, "{orbs}");
    }

    #[test]
    fn an_empty_pool_gives_nothing() {
        let mut life = life();
        life.remaining.values_mut().for_each(|left| *left = 0.0);
        life.stat_remaining
            .values_mut()
            .for_each(|left| *left = 0.0);
        assert_eq!(roll_recall(&life, &mut RunRng::new(4).fork("x")), None);
    }

    #[test]
    fn only_skills_with_xp_left_are_picked() {
        let mut life = life();
        life.remaining.insert(FORAGING, 0.0);
        life.stat_remaining.insert(Stat::Strength, 0.0);
        let rng = RunRng::new(5);
        for i in 0..50 {
            let (what, _) = roll_recall(&life, &mut rng.fork(&i.to_string())).unwrap();
            assert_eq!(what, Recalled::Skill(SWORD));
        }
    }

    #[test]
    fn same_seed_same_result() {
        let draw = |seed| {
            let mut life = life();
            let rng = RunRng::new(seed);
            let mut draws = Vec::new();
            for _ in 0..5 {
                let draw = roll_recall(&life, &mut rng.fork(&orb_stream_label(&life))).unwrap();
                take_from_pool(&mut life, draw.0, draw.1);
                draws.push(draw);
            }
            draws
        };
        assert_eq!(draw(42), draw(42));
        assert_ne!(draw(42), draw(43));
    }

    /// Orb stat XP ignores the race talent: an orc (Strength ×1.15) gains exactly what left
    /// the pool, so recovering never beats having kept the life.
    #[test]
    fn the_race_talent_does_not_apply_to_orb_xp() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use crate::content::BaseContentPlugin;
        use crate::content::races::ORC;
        use crate::core::CorePlugin;
        use crate::core::components::Player;
        use crate::core::profiles::{Profile, total_stat_xp};
        use crate::core::states::AppState;
        use crate::core::stats::Stats;
        use crate::progression::ProgressionPlugin;
        use crate::progression::api::ProgressionSystems;

        #[derive(Resource, Default)]
        struct Recalls(Vec<PastLifeRecalled>);
        fn log(mut reader: MessageReader<PastLifeRecalled>, mut log: ResMut<Recalls>) {
            log.0.extend(reader.read().copied());
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin, ProgressionPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / crate::core::GAMEPLAY_HZ,
            )))
            .init_resource::<Recalls>()
            .add_systems(FixedUpdate, log.after(ProgressionSystems))
            .insert_state(AppState::InRun);
        app.update();
        app.insert_resource(RunRng::new(9));

        // A past life that only trained Strength.
        let strength = HashMap::from([(Stat::Strength, 300.0)]);
        let mut profile = Profile::new("Ada");
        profile.past_life = Some(PastLife {
            character: CharacterId("orc_raider"),
            depth_reached: 3,
            skill_xp: HashMap::new(),
            remaining: HashMap::new(),
            stat_xp: strength.clone(),
            stat_remaining: strength,
        });
        let mut profiles = Profiles::default();
        profiles.slots[0] = Some(profile);
        profiles.active = Some(0);
        app.insert_resource(profiles);

        let player = app
            .world_mut()
            .spawn((Player, Race(ORC), Stats::new([10; 5])))
            .id();
        app.update();
        app.world_mut()
            .write_message(RecallPastLifeRequested { entity: player });
        app.update();
        app.update();

        let recalls = &app.world().resource::<Recalls>().0;
        assert_eq!(recalls.len(), 1);
        assert_eq!(recalls[0].what, Recalled::Stat(Stat::Strength));
        let progress = app.world().get::<Stats>(player).unwrap().trained[Stat::Strength.index()];
        let gained = total_stat_xp(10, progress.value, progress.xp);
        assert!(
            (gained - recalls[0].amount).abs() < 1e-2,
            "{gained} vs {}",
            recalls[0].amount
        );
    }
}
