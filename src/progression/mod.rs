//! Learn-by-doing progression: XP raises skills and stats, and skills/stats improve the character.
//!
//! - **Skills** (Foraging, Potion Making, Rune Reading, Sword, Light Armor...) level up from
//!   `SkillXpGained` along `skills::xp_to_next_level`. Every level gained writes a
//!   `SkillLeveledUp`.
//! - **Stats** (Strength, Toughness...) gain points from `StatXpGained` along
//!   `stats::stat_xp_to_next_point`, up to `MAX_STAT` (999).
//! - **Character level** (`Level` on players) is derived from skills, see
//!   [`xp::character_level`]: the average of the 3 best skill levels.
//! - **Proficiencies and Toughness** are trained here from combat facts (`DamageDealt`,
//!   `EntityDied`), with `difficulty::xp_scale` and per-enemy diminishing returns
//!   ([`xp::XpFatigue`]). Other skills and stats are trained by whoever does the action
//!   (crafting, foraging, runes, combat, player movement) by sending the XP messages.
//! - **Past Knowledge Orbs** (`RecallPastLifeRequested`) give back part of the past life's XP,
//!   see `past_life.rs` and `docs/design/progression.md`.
//!
//! ## Formulas for other modules
//! The pure functions in [`skill_bonuses`] and [`stat_bonuses`] say what levels and stats *do*
//! (brew failure, ink cost, damage multipliers, move speed...). They are re-exported here, so
//! use them as `crate::progression::brew_failure_chance(...)`. They are plain functions of
//! numbers (no ECS access), so calling them doesn't couple modules together.
//!
//! All XP application is gameplay: it runs in `FixedUpdate`, only while
//! `PauseState::Running`, in the [`ProgressionSystems`] set.

pub mod api;
mod past_life;
pub mod skill_bonuses;
pub mod stat_bonuses;
mod systems;
pub mod xp;

use bevy::prelude::*;

use api::ProgressionSystems;

use crate::core::states::PauseState;

pub use skill_bonuses::*;
pub use stat_bonuses::*;
pub use systems::{
    ARMOR_XP_PER_DAMAGE, STATUS_DAMAGE_XP_FACTOR, TOUGHNESS_XP_PER_DAMAGE, WEAPON_HIT_XP,
    WEAPON_KILL_XP,
};
pub use xp::{XpFatigue, apply_stat_xp, apply_xp, character_level, repeat_multiplier};

pub struct ProgressionPlugin;

impl Plugin for ProgressionPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        app.register_type::<XpFatigue>()
            .add_observer(systems::init_player_progression)
            .add_systems(
                FixedUpdate,
                (
                    systems::xp_from_combat,
                    past_life::recall_past_life,
                    systems::apply_skill_xp,
                    systems::apply_stat_xp,
                    systems::update_character_level,
                    systems::decay_fatigue,
                )
                    // `.chain()` runs them in this order, so combat XP written by the first
                    // system is applied in the same tick, and the level sees the new skills.
                    .chain()
                    .in_set(ProgressionSystems)
                    .run_if(in_state(PauseState::Running)),
            );
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::content::BaseContentPlugin;
    use crate::content::items::{IRON_MAIL, SWORD_ITEM};
    use crate::content::skills::{FORAGING, HEAVY_ARMOR, SWORD};
    use crate::core::CorePlugin;
    use crate::core::components::{Level, Player};
    use crate::core::items::{Equipment, ItemInstance};
    use crate::core::messages::{DamageDealt, DamageKind, EntityDied, SkillXpGained, StatXpGained};
    use crate::core::skills::{Skills, xp_to_next_level};
    use crate::core::states::AppState;
    use crate::core::stats::{Stat, Stats};
    use crate::progression::api::SkillLeveledUp;

    /// Collects level-ups so tests can inspect them after the messages are gone.
    #[derive(Resource, Default)]
    struct LevelUps(Vec<SkillLeveledUp>);

    fn collect_level_ups(mut reader: MessageReader<SkillLeveledUp>, mut log: ResMut<LevelUps>) {
        log.0.extend(reader.read().copied());
    }

    /// A headless app in a running run, where every `update()` runs exactly one fixed step.
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin, ProgressionPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / crate::core::GAMEPLAY_HZ,
            )))
            .init_resource::<LevelUps>()
            .add_systems(FixedUpdate, collect_level_ups.after(ProgressionSystems))
            .insert_state(AppState::InRun);
        app.update();
        app
    }

    fn spawn_player(app: &mut App) -> Entity {
        let player = app
            .world_mut()
            .spawn((Player, Stats::new([10; 5]), Equipment::default()))
            .id();
        app.update();
        player
    }

    fn run(app: &mut App, updates: usize) {
        for _ in 0..updates {
            app.update();
        }
    }

    #[test]
    fn players_get_skills_and_level() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        let entity = app.world().entity(player);
        assert!(entity.contains::<Skills>());
        assert!(entity.contains::<XpFatigue>());
        assert_eq!(entity.get::<Level>(), Some(&Level(1)));
    }

    #[test]
    fn xp_from_the_same_source_diminishes() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        let plant = app.world_mut().spawn_empty().id();
        let gain = |app: &mut App, source| {
            let before = app.world().get::<Stats>(player).unwrap().trained[Stat::Dexterity.index()];
            app.world_mut().write_message(StatXpGained {
                entity: player,
                stat: Stat::Dexterity,
                amount: 3.0,
                source,
            });
            run(app, 2);
            let after = app.world().get::<Stats>(player).unwrap().trained[Stat::Dexterity.index()];
            // Total XP ever put into the stat (a point gained resets the `xp` counter).
            let total = |p: crate::core::stats::StatProgress| {
                (0..p.value)
                    .map(crate::core::stats::stat_xp_to_next_point)
                    .sum::<f32>()
                    + p.xp
            };
            total(after) - total(before)
        };
        let first = gain(&mut app, Some(plant));
        for _ in 0..20 {
            gain(&mut app, Some(plant));
        }
        let later = gain(&mut app, Some(plant));
        assert!(
            later < first * 0.6,
            "repeated gains should shrink: {first} -> {later}"
        );
        // Without a source nothing diminishes.
        assert!((gain(&mut app, None) - first).abs() < 1e-3);
    }

    #[test]
    fn skill_xp_levels_up_and_fires_messages() {
        let mut app = test_app();
        let player = spawn_player(&mut app);

        // Enough for level 1 -> 3 in one message.
        let amount = xp_to_next_level(1) + xp_to_next_level(2) + 1.0;
        app.world_mut().write_message(SkillXpGained {
            entity: player,
            skill: FORAGING,
            amount,
            source: None,
        });
        run(&mut app, 3);

        let skills = app.world().get::<Skills>(player).unwrap();
        assert_eq!(skills.level(FORAGING), 3);
        let ups = &app.world().resource::<LevelUps>().0;
        let levels: Vec<u32> = ups.iter().map(|u| u.new_level).collect();
        assert_eq!(levels, vec![2, 3]);
        assert!(
            ups.iter()
                .all(|u| u.entity == player && u.skill == FORAGING)
        );
        // (3 + 1 + 1) / 3 = 1: one skill alone doesn't raise the character level much.
        assert_eq!(app.world().get::<Level>(player), Some(&Level(1)));
    }

    #[test]
    fn character_level_follows_skills() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        let big = (1..10).map(xp_to_next_level).sum::<f32>() + 1.0; // to level 10
        for skill in [FORAGING, SWORD, HEAVY_ARMOR] {
            app.world_mut().write_message(SkillXpGained {
                entity: player,
                skill,
                amount: big,
                source: None,
            });
        }
        run(&mut app, 3);
        assert_eq!(app.world().get::<Level>(player), Some(&Level(10)));
    }

    #[test]
    fn stat_xp_raises_trained_stats() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        app.world_mut().write_message(StatXpGained {
            entity: player,
            stat: Stat::Strength,
            amount: 12.5, // 6.0 + 6.1 -> two points
            source: None,
        });
        run(&mut app, 3);
        let stats = app.world().get::<Stats>(player).unwrap();
        assert_eq!(stats.trained(Stat::Strength), 12);
        assert_eq!(stats.trained(Stat::Agility), 10);
    }

    #[test]
    fn race_talent_speeds_up_its_stats() {
        use crate::content::races::ORC;
        use crate::core::components::Race;
        let mut app = test_app();
        let player = spawn_player(&mut app);
        app.world_mut().entity_mut(player).insert(Race(ORC));
        // 11 XP: two points for anyone at 10 needs 12.1 (6.0 + 6.1). The orc's talent
        // (Strength ×1.15) makes it 12.65; Agility isn't a talent and stays at one point.
        for stat in [Stat::Strength, Stat::Agility] {
            app.world_mut().write_message(StatXpGained {
                entity: player,
                stat,
                amount: 11.0,
                source: None,
            });
        }
        run(&mut app, 3);
        let stats = app.world().get::<Stats>(player).unwrap();
        assert_eq!(stats.trained(Stat::Strength), 12);
        assert_eq!(stats.trained(Stat::Agility), 11);
    }

    #[test]
    fn nothing_happens_while_paused() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        app.world_mut()
            .write_message(crate::core::messages::PauseRequested { paused: true });
        run(&mut app, 3);
        app.world_mut().write_message(SkillXpGained {
            entity: player,
            skill: FORAGING,
            amount: 1000.0,
            source: None,
        });
        run(&mut app, 3);
        assert_eq!(
            app.world().get::<Skills>(player).unwrap().level(FORAGING),
            1
        );
    }

    #[test]
    fn combat_trains_proficiencies_and_toughness() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        let items = app
            .world()
            .resource::<crate::core::registry::Registry<crate::core::items::ItemDef>>();
        let equipment = Equipment {
            weapon: Some(ItemInstance::from_def(items.get(SWORD_ITEM).unwrap())),
            armor: Some(ItemInstance::from_def(items.get(IRON_MAIL).unwrap())),
            backpack: None,
        };
        app.world_mut().entity_mut(player).insert(equipment);
        let enemy = app.world_mut().spawn(Level(1)).id();

        // The enemy hits the player for 20, the player hits back 4 times, then kills it.
        app.world_mut().write_message(DamageDealt {
            source: Some(enemy),
            target: player,
            amount: 20.0,
            kind: DamageKind::Attack,
        });
        for _ in 0..4 {
            app.world_mut().write_message(DamageDealt {
                source: Some(player),
                target: enemy,
                amount: 5.0,
                kind: DamageKind::Attack,
            });
        }
        app.world_mut().write_message(EntityDied {
            entity: enemy,
            killer: Some(player),
            position: Vec3::ZERO,
        });
        app.world_mut().despawn(enemy);
        run(&mut app, 3);

        let world = app.world();
        let skills = world.get::<Skills>(player).unwrap();
        // Armor: 20 dmg × 0.5 = 10 XP. Sword: 4 hits (5 XP, fatigued) + 20 kill XP ≈ 38.6 XP.
        assert!((skills.get(HEAVY_ARMOR).xp - 10.0).abs() < 1e-3);
        let sword = skills.get(SWORD).xp;
        assert!(sword > 35.0 && sword < 40.0, "sword xp {sword}");
        // Toughness: 20 × 0.5 = 10 XP → 10 -> 11 (6 XP), 4 XP left over.
        let stats = world.get::<Stats>(player).unwrap();
        assert_eq!(stats.trained(Stat::Toughness), 11);
        // The dead enemy is forgotten.
        assert!(world.get::<XpFatigue>(player).unwrap().sources.is_empty());
    }

    #[test]
    fn weak_enemies_give_less() {
        let mut app = test_app();
        let player = spawn_player(&mut app);
        app.world_mut().entity_mut(player).insert(Level(10));
        let critter = app.world_mut().spawn(Level(1)).id();
        app.world_mut().write_message(DamageDealt {
            source: Some(critter),
            target: player,
            amount: 100.0,
            kind: DamageKind::Attack,
        });
        run(&mut app, 3);
        // xp_scale(1, 10) = 0.05 -> 100 × 0.5 × 0.05 = 2.5 XP: not even one point.
        let stats = app.world().get::<Stats>(player).unwrap();
        assert_eq!(stats.trained(Stat::Toughness), 10);
        assert!((stats.trained[Stat::Toughness.index()].xp - 2.5).abs() < 1e-3);
    }
}
