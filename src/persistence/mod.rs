//! Everything that survives closing the game: profiles (with settings, past life and a run in
//! progress), the run save made on every floor entry, and the local leaderboard.
//!
//! All files are pretty-printed RON with a `version` field (see `files.rs`); the layout on disk
//! is described in `profile.rs`.
//!
//! ## How other modules use it
//! - **Menu (UI):** read `Res<Profiles>` / `Res<Leaderboard>` / `Res<SaveProblems>`; send
//!   `CreateProfileRequested`, `DeleteProfileRequested`, `SelectProfileRequested`,
//!   `ContinueRunRequested` (see `api.rs`).
//! - **Settings menu:** just change `Res<Settings>`; it is saved to the active profile.
//! - **Gameplay:** nothing to do. We listen to `FloorGenerated` (save the run) and `RunEnded`
//!   (leaderboard, profile stats, past life, delete the run save).
//!
//! ## Continue, step by step
//! 1. The menu sends `ContinueRunRequested`.
//! 2. We insert the saved `RunState` and its `RunRng`, and go to `AppState::InRun`.
//! 3. The `player` module spawns the player(s) as usual.
//! 4. We overwrite their components with the saved ones and send `TravelRequested { depth }`,
//!    so `world_gen` rebuilds the saved floor from the seed.
//!
//! Saves only happen on floor entry: quitting mid-floor resumes at the start of that floor.

pub mod api;
mod files;
mod leaderboard;
mod past_life;
mod profile;
mod systems;

use bevy::prelude::*;

use crate::core::settings::Settings;
use crate::core::states::AppState;
use crate::progression::api::ProgressionSystems;

pub use api::{Profiles, SaveProblems};
pub use files::{LoadError, SAVE_DIR_ENV, SaveDir, SaveFile, default_save_dir};
pub use leaderboard::{Leaderboard, LeaderboardEntry, MAX_LEADERBOARD_ENTRIES};
pub use past_life::{PastLife, total_skill_xp, total_stat_xp};
pub use profile::{
    PROFILE_SLOTS, PlayerSnapshot, Profile, ProfileInfo, ProfileStats, ProfilesIndex, RunSave,
    SaveProblem,
};

use systems::PendingRestore;

pub struct PersistencePlugin;

impl Plugin for PersistencePlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        crate::world_gen::api::register(app); // messages we send or read
        crate::progression::api::register(app); // PastLifeRecalled
        // `init_resource` keeps a `SaveDir` that a test or demo inserted before.
        app.init_resource::<SaveDir>()
            .init_resource::<Settings>()
            .add_systems(PreStartup, systems::load_everything)
            .add_systems(
                Update,
                (
                    systems::handle_profile_requests,
                    systems::save_settings_on_change.run_if(resource_changed::<Settings>),
                    systems::continue_run,
                    systems::restore_players
                        .run_if(in_state(AppState::InRun))
                        .run_if(resource_exists::<PendingRestore>),
                    systems::save_on_floor_entry,
                )
                    // `chain` runs them in this order. Bevy also applies `Commands` between
                    // chained systems, so e.g. a restore finished this frame is visible to
                    // the floor save right after it.
                    .chain(),
            )
            // Orbs are used on the gameplay clock; shrink the pool in the same fixed tick.
            .add_systems(
                FixedUpdate,
                systems::shrink_past_life_pool.after(ProgressionSystems),
            )
            .add_systems(PostUpdate, systems::record_run_end);
    }
}

/// Whole-plugin tests: they build small apps that share a save folder, "quit" by dropping the
/// app and "restart" by building a new one, to check what survives.
#[cfg(test)]
mod tests {
    use super::api::{
        ContinueRunRequested, CreateProfileRequested, DeleteProfileRequested,
        SelectProfileRequested,
    };
    use super::*;
    use crate::content::BaseContentPlugin;
    use crate::core::CorePlugin;
    use crate::core::components::{Health, Player};
    use crate::core::difficulty::PAST_LIFE_POOL_FRACTION;
    use crate::core::ids::{CharacterId, SkillId};
    use crate::core::items::Gold;
    use crate::core::messages::{FloorGenerated, RunEnded};
    use crate::core::skills::{SkillProgress, Skills};
    use crate::core::states::RunState;
    use crate::core::stats::{Stat, Stats};
    use crate::world_gen::api::TravelRequested;
    use files::TempDir;

    fn start_app(dir: &TempDir) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_resource(SaveDir(dir.0.clone()))
            .add_plugins((CorePlugin, BaseContentPlugin, PersistencePlugin));
        app.update();
        app
    }

    fn send<M: Message>(app: &mut App, message: M) {
        app.world_mut().write_message(message);
        app.update();
        app.update(); // state transitions and commands settle on the next frame
    }

    fn profiles(app: &App) -> &Profiles {
        app.world().resource::<Profiles>()
    }

    fn spawn_player(app: &mut App, gold: u32, foraging_level: u32) -> Entity {
        let mut skills = Skills::default();
        skills.progress.insert(
            SkillId("foraging"),
            SkillProgress {
                level: foraging_level,
                xp: 0.0,
            },
        );
        app.world_mut()
            .spawn((
                Player,
                Health::new(50.0),
                Gold(gold),
                skills,
                Stats::new([10; 5]),
            ))
            .id()
    }

    fn enter_floor(app: &mut App, depth: u32) {
        app.world_mut().resource_mut::<RunState>().depth = depth;
        send(app, FloorGenerated { depth });
    }

    #[test]
    fn profiles_and_settings_survive_restart() {
        let dir = TempDir::new("plugin_profiles");
        {
            let mut app = start_app(&dir);
            assert!(profiles(&app).slots.iter().all(Option::is_none));
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 0,
                    name: "Ada".into(),
                },
            );
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 2,
                    name: "  ".into(),
                },
            );
            assert_eq!(profiles(&app).active, Some(2));
            send(&mut app, SelectProfileRequested { slot: 0 });
            app.world_mut().resource_mut::<Settings>().move_button = MouseButton::Right;
            app.update();
            // Creating over a taken slot is refused and reported.
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 0,
                    name: "Eve".into(),
                },
            );
            assert_eq!(app.world().resource::<SaveProblems>().0.len(), 1);
        }
        let mut app = start_app(&dir);
        let p = profiles(&app);
        assert_eq!(p.get(0).unwrap().name, "Ada");
        assert_eq!(p.get(2).unwrap().name, "Profile 3");
        assert!(p.get(1).is_none());
        assert_eq!(p.active, Some(0), "last selected profile is remembered");
        assert_eq!(
            app.world().resource::<Settings>().move_button,
            MouseButton::Right
        );

        // Selecting the other profile loads its (default) settings.
        send(&mut app, SelectProfileRequested { slot: 2 });
        assert_eq!(
            app.world().resource::<Settings>().move_button,
            MouseButton::Left
        );

        send(&mut app, DeleteProfileRequested { slot: 2 });
        assert!(profiles(&app).get(2).is_none());
        assert_eq!(profiles(&app).active, None);
        drop(app);
        assert!(profiles(&start_app(&dir)).get(2).is_none());
    }

    #[test]
    fn run_save_and_continue() {
        let dir = TempDir::new("plugin_continue");
        let seed;
        {
            let mut app = start_app(&dir);
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 1,
                    name: "Ada".into(),
                },
            );
            app.world_mut()
                .insert_resource(NextState::Pending(AppState::InRun));
            app.update();
            spawn_player(&mut app, 120, 3);
            enter_floor(&mut app, 4);
            seed = app.world().resource::<RunState>().seed;
            assert!(profiles(&app).can_continue());
        }

        // Restart: the run is there; "Continue" restores it.
        let mut app = start_app(&dir);
        assert!(profiles(&app).can_continue());
        // A different run is rolled at startup; Continue must replace it.
        app.world_mut().resource_mut::<RunState>().seed = seed.wrapping_add(1);
        send(&mut app, ContinueRunRequested);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::InRun
        );
        assert_eq!(app.world().resource::<RunState>().seed, seed);
        assert_eq!(app.world().resource::<RunState>().depth, 4);

        // No player yet: the restore waits. Then the player module would spawn one.
        let player = spawn_player(&mut app, 0, 1);
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Gold>(player).unwrap().0, 120);
        assert_eq!(
            world
                .get::<Skills>(player)
                .unwrap()
                .level(SkillId("foraging")),
            3
        );
        let travels: Vec<u32> = world
            .resource::<Messages<TravelRequested>>()
            .iter_current_update_messages()
            .map(|t| t.depth)
            .collect();
        assert_eq!(travels, vec![4]);
    }

    #[test]
    fn run_end_records_leaderboard_and_past_life() {
        let dir = TempDir::new("plugin_run_end");
        {
            let mut app = start_app(&dir);
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 0,
                    name: "Ada".into(),
                },
            );
            app.world_mut()
                .insert_resource(NextState::Pending(AppState::InRun));
            app.update();
            let player = spawn_player(&mut app, 5, 2);
            app.world_mut().get_mut::<Stats>(player).unwrap().trained[Stat::Strength.index()]
                .value = 12;
            enter_floor(&mut app, 6);
            send(
                &mut app,
                RunEnded {
                    victory: false,
                    depth: 6,
                    elapsed_secs: 600.0,
                    cause: Some("Slain by a test".into()),
                },
            );
            assert!(!profiles(&app).can_continue());
        }
        let app = start_app(&dir);
        let board = app.world().resource::<Leaderboard>();
        assert_eq!(board.entries.len(), 1);
        let entry = &board.entries[0];
        assert_eq!((entry.depth, entry.victory), (6, false));
        assert_eq!(entry.profile.as_deref(), Some("Ada"));
        assert_eq!(entry.character, CharacterId("wanderer"));

        let profile = profiles(&app).get(0).unwrap();
        assert!(profile.run.is_none());
        assert_eq!((profile.stats.runs, profile.stats.best_depth), (1, 6));
        let life = profile.past_life.as_ref().unwrap();
        assert_eq!(life.depth_reached, 6);
        // 90% of what was earned (`PAST_LIFE_POOL_FRACTION`).
        assert_eq!(
            life.skill_xp[&SkillId("foraging")],
            total_skill_xp(2, 0.0) * PAST_LIFE_POOL_FRACTION
        );
        assert!(life.stat_xp.contains_key(&Stat::Strength));
    }

    /// Co-op: the past life is one joint pool, every player's XP added together.
    #[test]
    fn a_coop_past_life_is_one_joint_pool() {
        let dir = TempDir::new("plugin_joint_pool");
        let mut app = start_app(&dir);
        send(
            &mut app,
            CreateProfileRequested {
                slot: 0,
                name: "Ada".into(),
            },
        );
        app.world_mut()
            .insert_resource(NextState::Pending(AppState::InRun));
        app.update();
        spawn_player(&mut app, 0, 2);
        spawn_player(&mut app, 0, 3);
        send(
            &mut app,
            RunEnded {
                victory: false,
                depth: 4,
                elapsed_secs: 60.0,
                cause: None,
            },
        );
        let life = profiles(&app).get(0).unwrap().past_life.clone().unwrap();
        let earned = total_skill_xp(2, 0.0) + total_skill_xp(3, 0.0);
        let pool = life.skill_xp[&SkillId("foraging")];
        assert!(
            (pool - earned * PAST_LIFE_POOL_FRACTION).abs() < 1e-3,
            "{pool}"
        );
        assert_eq!(life.remaining, life.skill_xp);
    }

    /// Playing a character other than the Wanderer: the run save and the leaderboard remember
    /// who was played, and the past life counts only stats trained above the race's start.
    #[test]
    fn the_chosen_character_is_remembered() {
        use crate::content::characters::ORC_RAIDER;

        let dir = TempDir::new("plugin_character");
        {
            let mut app = start_app(&dir);
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 0,
                    name: "Ada".into(),
                },
            );
            app.world_mut()
                .insert_resource(NextState::Pending(AppState::InRun));
            app.update();
            app.world_mut().resource_mut::<RunState>().character = ORC_RAIDER;
            let player = spawn_player(&mut app, 0, 1);
            // Orcs start with Strength 16: training it to 17 is one point earned, not seven.
            app.world_mut().get_mut::<Stats>(player).unwrap().trained[Stat::Strength.index()]
                .value = 17;
            enter_floor(&mut app, 2);
        }

        // The run save keeps the character.
        let mut app = start_app(&dir);
        let saved = profiles(&app).get(0).unwrap().run.as_ref().unwrap();
        assert_eq!(saved.run.character, ORC_RAIDER);

        // The leaderboard and the past life too.
        send(&mut app, ContinueRunRequested);
        send(
            &mut app,
            RunEnded {
                victory: false,
                depth: 2,
                elapsed_secs: 60.0,
                cause: None,
            },
        );
        let board = app.world().resource::<Leaderboard>();
        assert_eq!(board.entries[0].character, ORC_RAIDER);
        let life = profiles(&app).get(0).unwrap().past_life.clone().unwrap();
        assert_eq!(
            life.stat_xp[&Stat::Strength],
            total_stat_xp(16, 17, 0.0) * PAST_LIFE_POOL_FRACTION
        );
    }

    /// Past Knowledge Orbs, end to end: using one grants XP from the profile's past life, the
    /// pool shrinks on disk (so quitting doesn't refill it), and once it is used up the orb is
    /// refused and kept.
    #[test]
    fn orbs_draw_from_the_saved_past_life_until_it_runs_out() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use crate::content::items::PAST_KNOWLEDGE_ORB;
        use crate::core::items::{Inventory, InventorySlot};
        use crate::core::rng::RunRng;
        use crate::effects::EffectsPlugin;
        use crate::effects::api::UseItemIntent;
        use crate::inventory::InventoryPlugin;
        use crate::progression::ProgressionPlugin;

        const FORAGING: SkillId = SkillId("foraging");

        // A headless run where every `update()` runs exactly one fixed (gameplay) step.
        fn orb_app(dir: &TempDir) -> App {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
                .insert_resource(SaveDir(dir.0.clone()))
                .add_plugins((CorePlugin, BaseContentPlugin, PersistencePlugin))
                // Effects uses the orb, inventory removes it (`ItemConsumed`), progression
                // grants the XP.
                .add_plugins((EffectsPlugin, InventoryPlugin, ProgressionPlugin))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                    1.0 / crate::core::GAMEPLAY_HZ,
                )));
            app.update();
            app
        }

        fn orbs(app: &App, player: Entity) -> u32 {
            app.world()
                .get::<Inventory>(player)
                .unwrap()
                .count(PAST_KNOWLEDGE_ORB)
        }

        fn total_foraging_xp(app: &App, player: Entity) -> f32 {
            let skills = app.world().get::<Skills>(player).unwrap();
            skills
                .progress
                .get(&FORAGING)
                .map_or(0.0, |p| total_skill_xp(p.level, p.xp))
        }

        fn pool(app: &App) -> f32 {
            let life = profiles(app).get(0).unwrap().past_life.as_ref().unwrap();
            life.remaining
                .values()
                .chain(life.stat_remaining.values())
                .sum()
        }

        let dir = TempDir::new("plugin_orbs");
        let start_pool;
        {
            let mut app = orb_app(&dir);
            send(
                &mut app,
                CreateProfileRequested {
                    slot: 0,
                    name: "Ada".into(),
                },
            );
            // A past life that only trained Foraging (to level 3).
            let mut skills = Skills::default();
            skills
                .progress
                .insert(FORAGING, SkillProgress { level: 3, xp: 0.0 });
            let life = PastLife::from_character(
                CharacterId("wanderer"),
                5,
                &skills,
                &Stats::new([10; 5]),
                [10; 5],
            );
            start_pool = life.skill_xp[&FORAGING];
            app.world_mut()
                .resource_mut::<Profiles>()
                .active_profile_mut()
                .unwrap()
                .past_life = Some(life);

            app.world_mut()
                .insert_resource(NextState::Pending(AppState::InRun));
            app.update();
            app.insert_resource(RunRng::new(11));
            let player = app
                .world_mut()
                .spawn((
                    Player,
                    Stats::new([10; 5]),
                    Inventory {
                        slots: vec![InventorySlot::Stack {
                            item: PAST_KNOWLEDGE_ORB,
                            amount: 20,
                        }],
                    },
                ))
                .id();
            app.update();

            // One orb: 15–25% of the original Foraging XP, out of the pool and into the player.
            app.world_mut().write_message(UseItemIntent {
                user: player,
                item: PAST_KNOWLEDGE_ORB,
            });
            app.update();
            app.update();
            assert_eq!(orbs(&app, player), 19);
            let gained = total_foraging_xp(&app, player);
            assert!(
                (0.15 * start_pool - 1e-3..=0.25 * start_pool + 1e-3).contains(&gained),
                "{gained} of {start_pool}"
            );
            assert!((pool(&app) - (start_pool - gained)).abs() < 1e-3);
        }

        // "Quit" and start again: the smaller pool was saved.
        let mut app = orb_app(&dir);
        let saved = pool(&app);
        assert!(saved < start_pool, "{saved} of {start_pool}");

        // Use orbs until the pool is empty: at most 25% each, so at least 4 in all.
        send(&mut app, SelectProfileRequested { slot: 0 });
        app.world_mut()
            .insert_resource(NextState::Pending(AppState::InRun));
        app.update();
        app.insert_resource(RunRng::new(11));
        let player = app
            .world_mut()
            .spawn((
                Player,
                Stats::new([10; 5]),
                Inventory {
                    slots: vec![InventorySlot::Stack {
                        item: PAST_KNOWLEDGE_ORB,
                        amount: 10,
                    }],
                },
            ))
            .id();
        app.update();
        for _ in 0..10 {
            app.world_mut().write_message(UseItemIntent {
                user: player,
                item: PAST_KNOWLEDGE_ORB,
            });
            app.update();
            app.update();
        }
        assert!(pool(&app) <= 0.0);
        let used = 10 - orbs(&app, player);
        assert!((3..10).contains(&used), "{used} orbs used");
        assert!((total_foraging_xp(&app, player) - saved).abs() < 1e-2);
        // The pool is empty on disk too, and the leftover orbs were kept.
        drop(app);
        let app = orb_app(&dir);
        assert!(pool(&app) <= 0.0);
    }

    #[test]
    fn broken_files_are_reported_at_startup() {
        let dir = TempDir::new("plugin_broken");
        std::fs::write(dir.0.join("leaderboard.ron"), "(version: 0, data: ())").unwrap();
        let app = start_app(&dir);
        let problems = &app.world().resource::<SaveProblems>().0;
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0].message.contains("older version"),
            "{}",
            problems[0]
        );
        assert!(app.world().resource::<Leaderboard>().entries.is_empty());
    }
}
