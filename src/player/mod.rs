//! The player character: spawning, click-to-move input, and walking along the floor's point
//! graph (for players *and* AI).
//!
//! - [`spawn`]: on `FloorGenerated`, spawn the player at the floor's `PlayerStart`, or move the
//!   existing players there (sending `Teleported`).
//! - [`input`]: mouse and keyboard → intents (`MoveToIntent`, `AttackIntent`, `InteractIntent`,
//!   `UseAbilityIntent`, `UseItemIntent`, `ThrowItemIntent`), plus the click marker.
//! - [`movement`]: `MoveToIntent` → A* path → walking at `MoveSpeed`. Used by monsters too.
//! - [`health`]: max health follows effective Toughness.
//! - [`training`]: moving near enemies trains Agility.
//!
//! ## Which clock runs what
//! - **Input** runs in `Update` (every frame, so no key press is missed) and only writes intents.
//! - **Movement**, walking up to things before interacting, and Agility training run in
//!   `FixedUpdate` (gameplay that depends on time), only while `PauseState::Running`.
//! - **Spawning** and **max health** are bookkeeping, in `Update` while in a run.
//!
//! Bevy keeps messages until the fixed step after they were written has run, so an intent
//! written in `Update` is always seen by the `FixedUpdate` systems.

pub mod api;
pub mod health;
pub mod input;
pub mod movement;
pub mod reach;
pub mod spawn;
pub mod training;

use bevy::prelude::*;

use api::{MovementSystems, PlayerInputSystems};

use crate::core::states::{AppState, PauseState};

pub use health::BaseMaxHealth;
pub use input::{ClickMarker, ClickTarget, CursorPick, PendingInteraction, ThrowMode};
pub use movement::WalkPath;
pub use training::AgilityTraining;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        crate::effects::api::register(app); // messages we send or read
        app.register_type::<WalkPath>()
            .register_type::<BaseMaxHealth>()
            .register_type::<AgilityTraining>()
            .register_type::<ThrowMode>()
            .register_type::<PendingInteraction>()
            .add_observer(movement::add_walker_components)
            .add_systems(
                Update,
                (
                    // Input → intents. Not while paused or frozen: clicks on a window must not
                    // make the character walk once the window closes.
                    (input::mouse_input, input::keyboard_input)
                        .in_set(PlayerInputSystems)
                        .run_if(in_state(PauseState::Running)),
                    input::animate_click_markers,
                    spawn::place_players_on_new_floor,
                    health::sync_max_health,
                )
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                FixedUpdate,
                (
                    (
                        movement::start_walks,
                        movement::follow_paths,
                        movement::snap_strays,
                    )
                        .chain()
                        .in_set(MovementSystems),
                    // After movement, so they see where everyone stands this tick.
                    (
                        input::finish_interactions,
                        training::train_agility_near_enemies,
                    )
                        .after(MovementSystems),
                )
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
    use crate::core::CorePlugin;
    use crate::core::components::{Faction, FloorPos, Health, Interactable, Player, Velocity};
    use crate::core::grid::{FloorGrid, Spawn, SpawnKind, Terrain};
    use crate::core::messages::{
        FloorGenerated, InteractIntent, MoveToIntent, StatXpGained, Teleported,
    };
    use crate::core::stats::{Stat, Stats};

    /// 6×6 ground floor with a wall across column 2 (gap at the top), player start at (0, 0).
    fn floor() -> FloorGrid {
        let (columns, rows) = (6, 6);
        let mut grid = FloorGrid::lattice(0, columns, rows);
        for z in 0..rows {
            for x in 0..columns {
                let id = FloorGrid::lattice_id(columns, x, z);
                grid.point_mut(id).terrain = if x == 2 && z < rows - 1 {
                    Terrain::Wall
                } else {
                    Terrain::Ground
                };
            }
        }
        grid.spawns.push(Spawn {
            point: FloorGrid::lattice_id(columns, 0, 0),
            kind: SpawnKind::PlayerStart,
        });
        grid.finish();
        grid
    }

    /// A headless app in a run, on `floor()`, with the player spawned. Every `update` advances
    /// time by one fixed tick.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            // Keeps `GlobalTransform` up to date (walking up to interactables reads it).
            bevy::transform::TransformPlugin,
        ))
        .add_plugins((CorePlugin, BaseContentPlugin, PlayerPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / crate::core::GAMEPLAY_HZ,
        )))
        // Input systems need these; `DefaultPlugins` would add them.
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Assets<Mesh>>()
        .insert_resource(floor())
        .insert_state(AppState::InRun);
        app.update();
        app.world_mut().write_message(FloorGenerated { depth: 0 });
        app.update();
        app.update();
        app
    }

    fn player(app: &mut App) -> Entity {
        app.world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap()
    }

    fn messages<M: Message + Clone>(app: &App) -> Vec<M> {
        let messages = app.world().resource::<Messages<M>>();
        messages.iter_current_update_messages().cloned().collect()
    }

    #[test]
    fn the_player_spawns_at_the_start_with_everything() {
        let mut app = app();
        let player = player(&mut app);
        let world = app.world();
        let start = world
            .resource::<FloorGrid>()
            .world_pos(FloorGrid::lattice_id(6, 0, 0));
        assert_eq!(world.get::<Transform>(player).unwrap().translation, start);
        assert!(world.get::<Health>(player).is_some());
        assert!(world.get::<Stats>(player).is_some());
        assert!(world.get::<WalkPath>(player).is_some());
        assert_eq!(world.get::<Faction>(player), Some(&Faction::Player));
    }

    #[test]
    fn a_new_floor_moves_the_player_instead_of_spawning_another() {
        let mut app = app();
        let player = player(&mut app);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = Vec3::splat(3.0);
        app.world_mut().write_message(FloorGenerated { depth: 1 });
        app.update();
        let teleports: Vec<Teleported> = messages(&app);
        assert!(teleports.iter().any(|t| t.entity == player));
        let count = app
            .world_mut()
            .query_filtered::<(), With<Player>>()
            .iter(app.world())
            .count();
        assert_eq!(count, 1);
        let start = app
            .world()
            .resource::<FloorGrid>()
            .world_pos(FloorGrid::lattice_id(6, 0, 0));
        assert_eq!(
            app.world().get::<Transform>(player).unwrap().translation,
            start
        );
    }

    #[test]
    fn clicking_beyond_a_wall_walks_around_it() {
        let mut app = app();
        let player = player(&mut app);
        let goal = FloorGrid::lattice_id(6, 4, 0);
        let destination = app.world().resource::<FloorGrid>().world_pos(goal);
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination,
        });
        let mut walked_through_gap = false;
        let mut max_speed: f32 = 0.0;
        for _ in 0..60 * 15 {
            app.update();
            let world = app.world();
            let pos = world.get::<FloorPos>(player).unwrap().0;
            let grid = world.resource::<FloorGrid>();
            assert!(grid.is_walkable(pos), "walked onto {pos:?}");
            walked_through_gap |= pos == FloorGrid::lattice_id(6, 2, 5);
            max_speed = max_speed.max(world.get::<Velocity>(player).unwrap().0.length());
        }
        let world = app.world();
        assert!(walked_through_gap);
        assert_eq!(world.get::<FloorPos>(player).unwrap().0, goal);
        assert!(
            world
                .get::<Transform>(player)
                .unwrap()
                .translation
                .distance(destination)
                < 1e-3
        );
        assert_eq!(world.get::<Velocity>(player).unwrap().0, Vec3::ZERO);
        // Never faster than MoveSpeed (4 m/s) × the small Agility bonus.
        assert!(max_speed > 3.9 && max_speed < 4.1, "max speed {max_speed}");
    }

    /// Bug 3 of the first playtest: a chest could be opened through a wall or from the foot of a
    /// cliff, because only the straight-line distance was checked. Here the chest stands on a
    /// little plateau right next to the path, with no ramp up: close, but out of reach.
    #[test]
    fn a_chest_you_cannot_get_to_is_not_opened() {
        let mut app = app();
        let player = player(&mut app);
        let ledge = FloorGrid::lattice_id(6, 1, 3);
        {
            let mut grid = app.world_mut().resource_mut::<FloorGrid>();
            grid.point_mut(ledge).height = 1;
            grid.finish();
        }
        let chest_at = app.world().resource::<FloorGrid>().world_pos(ledge);
        let chest = app
            .world_mut()
            .spawn((
                Transform::from_translation(chest_at),
                Interactable { radius: 1.5 },
            ))
            .id();
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: chest_at,
        });
        app.world_mut()
            .entity_mut(player)
            .insert(PendingInteraction { target: chest });

        let mut interactions = Vec::new();
        let mut refused = Vec::new();
        for _ in 0..60 * 5 {
            app.update();
            interactions.extend(messages::<InteractIntent>(&app));
            refused.extend(messages::<api::InteractionOutOfReach>(&app));
        }
        // The walk ends right below the ledge (2 m away), but there is no way up.
        let pos = app.world().get::<Transform>(player).unwrap().translation;
        assert!(pos.xz().distance(chest_at.xz()) < 2.1, "{pos}");
        assert!(interactions.is_empty(), "{interactions:?}");
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].target, chest);
        assert!(app.world().get::<PendingInteraction>(player).is_none());
    }

    /// Bug 4 of the first playtest: the player walked into chests and stood inside them. A walk
    /// to a chest (or to the ground it stands on) now ends on the point next to it.
    #[test]
    fn walks_end_beside_a_chest_not_inside_it() {
        use crate::chests::api::{Chest, LootTableId};
        let mut app = app();
        let player = player(&mut app);
        let chest_point = FloorGrid::lattice_id(6, 0, 3);
        let chest_at = app.world().resource::<FloorGrid>().world_pos(chest_point);
        app.world_mut().spawn((
            Chest {
                locked: false,
                table: LootTableId("chest"),
                depth: 0,
            },
            FloorPos(chest_point),
            Transform::from_translation(chest_at),
        ));
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: chest_at,
        });
        for _ in 0..60 * 5 {
            app.update();
        }
        let pos = app.world().get::<Transform>(player).unwrap().translation;
        let next_to = app
            .world()
            .resource::<FloorGrid>()
            .world_pos(FloorGrid::lattice_id(6, 0, 2));
        assert!(pos.distance(next_to) < 1e-3, "stopped at {pos}");
    }

    #[test]
    fn walking_to_something_interactable_interacts_on_arrival() {
        let mut app = app();
        let player = player(&mut app);
        let chest_point = FloorGrid::lattice_id(6, 0, 3);
        let chest_at = app.world().resource::<FloorGrid>().world_pos(chest_point);
        let chest = app
            .world_mut()
            .spawn((
                Transform::from_translation(chest_at),
                Interactable { radius: 1.5 },
            ))
            .id();
        // What a click on the chest does:
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: chest_at,
        });
        app.world_mut()
            .entity_mut(player)
            .insert(PendingInteraction { target: chest });

        let mut interactions = Vec::new();
        for _ in 0..60 * 5 {
            app.update();
            interactions.extend(messages::<InteractIntent>(&app));
        }
        assert_eq!(interactions.len(), 1);
        assert_eq!(interactions[0].target, Some(chest));
        // Stopped within reach instead of walking onto the chest.
        let pos = app.world().get::<Transform>(player).unwrap().translation;
        assert!(pos.distance(chest_at) <= 1.5 + 1e-3);
        assert!(pos.distance(chest_at) > 0.5);
    }

    #[test]
    fn moving_near_enemies_trains_agility() {
        let mut app = app();
        let player = player(&mut app);
        let grid = app.world().resource::<FloorGrid>().clone();
        app.world_mut().spawn((
            Transform::from_translation(grid.world_pos(FloorGrid::lattice_id(6, 1, 3))),
            Faction::Hostile,
        ));
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: grid.world_pos(FloorGrid::lattice_id(6, 0, 4)),
        });
        let mut agility_xp = 0.0;
        for _ in 0..60 * 3 {
            app.update();
            agility_xp += messages::<StatXpGained>(&app)
                .iter()
                .filter(|xp| xp.stat == Stat::Agility && xp.entity == player)
                .map(|xp| xp.amount)
                .sum::<f32>();
        }
        assert!(
            agility_xp > 0.0 && agility_xp < 1.0,
            "agility xp {agility_xp}"
        );
    }

    #[test]
    fn toughness_raises_max_health() {
        let mut app = app();
        let player = player(&mut app);
        let before = *app.world().get::<Health>(player).unwrap();
        app.world_mut().get_mut::<Stats>(player).unwrap().gear[Stat::Toughness.index()] = 100.0;
        app.update();
        let after = *app.world().get::<Health>(player).unwrap();
        assert!((after.max - before.max - 40.0).abs() < 1e-3);
        assert!((after.current - before.current - 40.0).abs() < 1e-3);
    }
}
