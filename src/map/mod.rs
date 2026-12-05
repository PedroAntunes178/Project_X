//! Map, mini-map, fog of war and line of sight.
//!
//! - [`explore`]: what the players see (sight radius + `FloorGrid::line_of_sight`), marking it in
//!   the floor's `FloorMemory`, the Cartographer's Scroll (`RevealFloorRequested`) and opening
//!   secret walls by clicking them.
//! - [`raster`]: draws the explored floor into a small image, quad by quad (pure code).
//! - [`view`]: the mini-map (top right) and the full map window (map key, Space by default).
//! - [`fog`]: fog of war rules in the 3D world (how covered each point is, hidden chunks and
//!   monsters).
//! - [`clouds`]: what the fog looks like: a bank of drifting clouds, misty at its edges.
//!
//! ## Data flow
//! Everything starts from `RunState::floor_memory[depth]` (saved with the run): the explored
//! points and the opened secret walls. Exploring writes it; the map image, the icons and the fog
//! of war are all *drawn from it* every frame (only the parts that changed are redrawn). So a
//! floor you come back to (Returning Feather, a loaded save) shows exactly what you remembered.
//!
//! ## For other modules
//! - Reveal the current floor: send `api::RevealFloorRequested` (the `effects` module does, for
//!   the Cartographer's Scroll).
//! - Secret walls are opened here: the `FloorGrid` point becomes `Ground` and its id goes into
//!   `FloorMemory::opened_points` (which `world_gen` applies when the floor is rebuilt).
//!
//! ## Which clock?
//! - Sight, reveal, the map image and the views are bookkeeping and visuals: `Update`, while in
//!   a run, also while the game is frozen (the full map is a window, and freezes single-player).
//! - Opening a secret wall changes walkability (gameplay) and follows movement: `FixedUpdate`,
//!   only while the game is running.
//! - Fog of war only sets `Visibility` and moves clouds: `PostUpdate`, right before Bevy
//!   computes transforms and visibility.

pub mod api;
pub mod clouds;
pub mod explore;
pub mod fog;
pub mod raster;
pub mod view;

use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use crate::core::states::{AppState, PauseState};

pub use explore::{
    SIGHT_RADIUS, mark_seen, open_secret_wall, reveal_floor, secret_wall_near, visible_points,
};

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        clouds::add_cloud_material(app);
        app.init_resource::<explore::Sight>()
            .init_resource::<fog::FogCover>()
            .init_resource::<clouds::Clouds>()
            .init_resource::<view::MapTexture>()
            .add_systems(OnEnter(AppState::InRun), view::spawn_mini_map)
            .add_systems(
                OnExit(AppState::InRun),
                (view::forget_map, clouds::forget_clouds),
            )
            // Bookkeeping and visuals.
            .add_systems(
                Update,
                (
                    (explore::reveal_on_request, explore::update_sight),
                    view::toggle_full_map,
                    view::update_map_texture,
                    (view::update_views, view::hide_mini_map_under_full_map),
                )
                    .chain()
                    .run_if(in_state(AppState::InRun)),
            )
            // Gameplay: opening secret walls.
            .add_systems(
                FixedUpdate,
                (
                    explore::forget_secret_walks_on_new_floor,
                    explore::notice_secret_clicks,
                    explore::open_found_secrets,
                )
                    .chain()
                    .run_if(in_state(PauseState::Running)),
            )
            // Fog of war: after everything spawned this frame, before transforms and visibility
            // are computed.
            .add_systems(
                PostUpdate,
                (
                    fog::update_fog_cover,
                    (
                        fog::hide_unexplored_chunks,
                        fog::hide_unseen_entities,
                        fog::hide_unseen_remains,
                        (
                            clouds::build_clouds,
                            clouds::fade_clouds,
                            clouds::drift_puffs,
                        )
                            .chain(),
                    ),
                )
                    .chain()
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(AppState::InRun)),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::BaseContentPlugin;
    use crate::core::CorePlugin;
    use crate::core::components::{FloorPos, Player};
    use crate::core::grid::{FloorGrid, Terrain};
    use crate::core::messages::MoveToIntent;
    use crate::core::states::RunState;
    use crate::map::api::RevealFloorRequested;
    use explore::tests::{id, walled_grid};

    /// A run on the walled test floor (depth 1) with one player at (2, 3). The exploration
    /// systems run in `Update` here, so one `app.update()` is one step of everything.
    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin))
            .insert_state(AppState::InRun)
            .init_resource::<explore::Sight>()
            .add_systems(
                Update,
                (
                    explore::reveal_on_request,
                    explore::update_sight,
                    explore::notice_secret_clicks,
                    explore::open_found_secrets,
                )
                    .chain(),
            );
        api::register(&mut app);
        app.update(); // core rolls the run
        let grid = walled_grid();
        let start = grid.world_pos(id(2, 3));
        app.insert_resource(grid);
        let player = app
            .world_mut()
            .spawn((
                Player,
                FloorPos(id(2, 3)),
                Transform::from_translation(start),
            ))
            .id();
        app.update();
        (app, player)
    }

    fn explored(app: &App, point: crate::core::grid::PointId) -> bool {
        app.world()
            .resource::<RunState>()
            .memory(1)
            .is_some_and(|m| m.is_explored(point))
    }

    #[test]
    fn walking_explores_and_the_memory_keeps_it() {
        let (mut app, player) = app();
        assert!(explored(&app, id(2, 3)));
        assert!(
            explored(&app, id(4, 3)),
            "the secret wall is seen (as a wall)"
        );
        assert!(!explored(&app, id(5, 3)), "the room behind it isn't");
        assert!(!explored(&app, id(8, 6)), "too far");

        // Walk to the far corner: more is explored, and what was seen stays explored.
        let corner = app.world().resource::<FloorGrid>().world_pos(id(8, 0));
        app.world_mut()
            .entity_mut(player)
            .insert((FloorPos(id(8, 0)), Transform::from_translation(corner)));
        app.update();
        assert!(explored(&app, id(8, 6)));
        assert!(explored(&app, id(2, 3)));
    }

    #[test]
    fn remains_show_only_while_seen() {
        let (mut app, _player) = app();
        app.add_systems(
            Update,
            fog::hide_unseen_remains.after(explore::update_sight),
        );
        let grid = app.world().resource::<FloorGrid>();
        let (near, far) = (grid.world_pos(id(2, 3)), grid.world_pos(id(5, 3)));
        let mut spawn = |at: Vec3| {
            app.world_mut()
                .spawn((
                    crate::animation::api::Remains,
                    Transform::from_translation(at),
                    Visibility::default(),
                ))
                .id()
        };
        let (seen, behind_the_wall) = (spawn(near), spawn(far));
        app.update();
        let visibility = |e: Entity| *app.world().get::<Visibility>(e).unwrap();
        assert_eq!(visibility(seen), Visibility::Inherited);
        assert_eq!(visibility(behind_the_wall), Visibility::Hidden);
    }

    #[test]
    fn clicking_a_secret_wall_opens_it_when_close() {
        let (mut app, player) = app();
        let wall = app.world().resource::<FloorGrid>().world_pos(id(4, 3));
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: wall,
        });
        app.update();
        // Still two points away (4 m): not open yet.
        assert_eq!(
            app.world().resource::<FloorGrid>().terrain(id(4, 3)),
            Terrain::SecretWall
        );

        // The movement module walks the player next to it.
        let next_to = app.world().resource::<FloorGrid>().world_pos(id(3, 3));
        app.world_mut()
            .entity_mut(player)
            .insert((FloorPos(id(3, 3)), Transform::from_translation(next_to)));
        app.update();
        assert_eq!(
            app.world().resource::<FloorGrid>().terrain(id(4, 3)),
            Terrain::Ground
        );
        let run = app.world().resource::<RunState>();
        assert!(run.memory(1).unwrap().opened_points.contains(&id(4, 3)));

        // The grid changed, so the sight is recomputed: the room is seen now.
        app.update();
        assert!(explored(&app, id(5, 3)));
    }

    #[test]
    fn another_click_cancels_the_secret_walk() {
        let (mut app, player) = app();
        let world_pos = |app: &App, p| app.world().resource::<FloorGrid>().world_pos(p);
        let wall = world_pos(&app, id(4, 3));
        let elsewhere = world_pos(&app, id(0, 0));
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: wall,
        });
        app.update();
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: elsewhere,
        });
        app.update();
        let next_to = world_pos(&app, id(3, 3));
        app.world_mut()
            .entity_mut(player)
            .insert((FloorPos(id(3, 3)), Transform::from_translation(next_to)));
        app.update();
        assert_eq!(
            app.world().resource::<FloorGrid>().terrain(id(4, 3)),
            Terrain::SecretWall,
            "walking past doesn't open it"
        );
    }

    #[test]
    fn the_full_map_belongs_to_whoever_opened_it() {
        use crate::core::party::{ControlledBy, PlayerDevice, WindowOwner};
        use crate::map::api::ToggleMapRequested;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin))
            .insert_state(AppState::InRun)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<view::MapTexture>()
            .add_systems(Update, view::toggle_full_map);
        api::register(&mut app);
        // Player 1 on the keyboard, Player 2 on a (made-up) controller.
        let pad = app.world_mut().spawn_empty().id();
        let first = app
            .world_mut()
            .spawn((Player, ControlledBy(PlayerDevice::KeyboardMouse)))
            .id();
        let second = app
            .world_mut()
            .spawn((Player, ControlledBy(PlayerDevice::Gamepad(pad))))
            .id();
        app.update();
        let owners = |app: &mut App| -> Vec<Entity> {
            app.world_mut()
                .query_filtered::<&WindowOwner, With<view::FullMap>>()
                .iter(app.world())
                .map(|owner| owner.0)
                .collect()
        };
        let press_map_key = |app: &mut App| {
            let key = app
                .world()
                .resource::<crate::core::settings::Settings>()
                .keys
                .map;
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(key);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(key);
            keys.clear();
            app.update();
        };
        let request = |app: &mut App, player: Entity| {
            app.world_mut().write_message(ToggleMapRequested { player });
            app.update();
        };

        // Player 2's Select opens Player 2's map.
        request(&mut app, second);
        assert_eq!(owners(&mut app), vec![second]);
        // Player 1's Select or map key doesn't close it (it used to: Select was a tap of M).
        request(&mut app, first);
        press_map_key(&mut app);
        assert_eq!(owners(&mut app), vec![second]);
        // Player 2's Select closes it.
        request(&mut app, second);
        assert!(owners(&mut app).is_empty());

        // The map key opens the keyboard player's map.
        press_map_key(&mut app);
        assert_eq!(owners(&mut app), vec![first]);
        request(&mut app, second);
        assert_eq!(owners(&mut app), vec![first]);
        press_map_key(&mut app);
        assert!(owners(&mut app).is_empty());
    }

    #[test]
    fn the_scroll_reveals_the_floor() {
        let (mut app, player) = app();
        app.world_mut()
            .write_message(RevealFloorRequested { requester: player });
        app.update();
        let run = app.world().resource::<RunState>();
        let grid = app.world().resource::<FloorGrid>();
        assert!(run.memory(1).unwrap().revealed);
        assert_eq!(
            grid.terrain(id(4, 3)),
            Terrain::SecretWall,
            "revealed, not opened"
        );
    }
}
