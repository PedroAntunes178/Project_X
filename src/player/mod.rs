//! The player character: spawning, click-to-move input, and walking along the floor's point
//! graph (for players *and* AI).
//!
//! - [`spawn`]: on `FloorGenerated`, spawn the player at the floor's `PlayerStart`, or move the
//!   existing players there (sending `Teleported`).
//! - [`gamepad`]: controller → the same intents (left stick walks, buttons cast, use and
//!   throw, LT and the right stick select).
//! - [`input`]: mouse and keyboard → intents (`MoveToIntent`, `AttackIntent`, `InteractIntent`,
//!   `UseAbilityIntent`, `UseItemIntent`, `ThrowItemIntent`, `SelectIntent`,
//!   `QuickInteractIntent`), plus the click marker and each player's `Selection`.
//! - [`pick`]: the generous pick: a click near a monster or thing counts as clicking it.
//! - [`fight_back`]: an idle player who is hit by a monster attacks it.
//! - [`movement`]: `MoveToIntent` → A* path → walking at `MoveSpeed`. Used by monsters too.
//! - [`dodge`]: Shift (or B) → a dash or a roll along the floor's points (task 36).
//! - [`devices`]: local co-op: which device drives which player (claiming, an unplugged
//!   controller, leaving in the hub).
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
pub mod devices;
pub mod dodge;
pub mod fight_back;
pub mod gamepad;
pub mod health;
pub mod input;
pub mod movement;
pub mod pick;
pub mod reach;
pub mod spawn;
pub mod training;

use bevy::prelude::*;

use api::{MovementSystems, PlayerInputSystems};

use crate::combat::api::CombatSystems;
use crate::core::states::{AppState, PauseState};
use crate::world_gen::api::FloorBuildSystems;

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
            .register_type::<api::Selection>()
            .register_type::<BaseMaxHealth>()
            .register_type::<AgilityTraining>()
            .register_type::<ThrowMode>()
            .register_type::<PendingInteraction>()
            .register_type::<api::Dodger>()
            .register_type::<api::DodgeCooldown>()
            .register_type::<api::Dodging>()
            .add_observer(movement::add_walker_components)
            .add_systems(
                Update,
                (
                    // Input → intents. Not while paused or frozen: clicks on a window must not
                    // make the character walk once the window closes.
                    (
                        input::mouse_input,
                        input::keyboard_input,
                        input::selection_keys,
                        dodge::dodge_keys,
                        gamepad::gamepad_buttons,
                    )
                        .in_set(PlayerInputSystems)
                        .run_if(in_state(PauseState::Running)),
                    // Selection is bookkeeping (no time involved): applied right after input,
                    // and dropped when its target is gone or the floor changes.
                    // Devices: after input, so the press that claims a player only claims it
                    // (that player's input counts from the next frame on).
                    (
                        // Needs Bevy's gamepad messages (not in headless tests).
                        devices::release_unplugged_pads.run_if(resource_exists::<
                            Messages<bevy::input::gamepad::GamepadConnectionEvent>,
                        >),
                        devices::claim_devices,
                    )
                        .chain()
                        .after(PlayerInputSystems),
                    devices::leave_party,
                    (input::apply_selections, input::clear_lost_selections)
                        .chain()
                        .after(PlayerInputSystems),
                    input::animate_click_markers,
                    // In the frame the new floor is built, not the one after.
                    spawn::place_players_on_new_floor.after(FloorBuildSystems),
                    health::sync_max_health,
                    dodge::add_dodgers,
                )
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                FixedUpdate,
                (
                    // The interact key becomes walks, attacks or interactions; before movement
                    // so a walk it starts begins this tick.
                    input::quick_interact.before(MovementSystems),
                    // The left stick walks: a new short walk every tick while it's pushed.
                    gamepad::stick_movement.before(MovementSystems),
                    // Dodges start before movement (they replace the walk this very tick).
                    (dodge::tick_cooldowns, dodge::start_dodges)
                        .chain()
                        .before(MovementSystems),
                    // Hits taken rumble the controller (needs Bevy's gilrs backend).
                    gamepad::rumble_on_hits.run_if(resource_exists::<Messages<
                        bevy::input::gamepad::GamepadRumbleRequest,
                    >>),
                    (
                        movement::start_walks,
                        movement::follow_paths,
                        dodge::move_dodgers,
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
                    // After combat, so it sees this tick's hits.
                    fight_back::fight_back
                        .after(CombatSystems)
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

    /// Spawns a chest-like interactable on lattice point (x, z).
    fn spawn_chest(app: &mut App, x: u32, z: u32) -> (Entity, Vec3) {
        let at = app
            .world()
            .resource::<FloorGrid>()
            .world_pos(FloorGrid::lattice_id(6, x, z));
        let chest = app
            .world_mut()
            .spawn((
                Transform::from_translation(at),
                Interactable { radius: 1.5 },
            ))
            .id();
        (chest, at)
    }

    #[test]
    fn space_with_a_selected_chest_walks_there_and_opens_it() {
        let mut app = app();
        let player = player(&mut app);
        let (chest, _) = spawn_chest(&mut app, 0, 4);
        app.world_mut().write_message(api::SelectIntent {
            player,
            target: Some(chest),
        });
        app.update();
        assert_eq!(
            app.world().get::<api::Selection>(player),
            Some(&api::Selection { target: chest })
        );
        app.world_mut().write_message(api::QuickInteractIntent {
            player,
            attack_nearest: false,
        });
        let mut interactions = Vec::new();
        for _ in 0..60 * 5 {
            app.update();
            interactions.extend(messages::<InteractIntent>(&app));
        }
        assert_eq!(interactions.len(), 1);
        assert_eq!(interactions[0].target, Some(chest));
    }

    #[test]
    fn space_with_nothing_selected_only_uses_what_is_in_reach() {
        let mut app = app();
        let player = player(&mut app);
        // Far away: Space does nothing (and doesn't walk there).
        let (_far, _) = spawn_chest(&mut app, 0, 5);
        app.world_mut().write_message(api::QuickInteractIntent {
            player,
            attack_nearest: false,
        });
        for _ in 0..10 {
            app.update();
            assert!(messages::<InteractIntent>(&app).is_empty());
            assert!(messages::<MoveToIntent>(&app).is_empty());
        }
        // Right next to the player: used at once.
        let (near, _) = spawn_chest(&mut app, 0, 1);
        app.update();
        app.world_mut().write_message(api::QuickInteractIntent {
            player,
            attack_nearest: false,
        });
        let mut interactions = Vec::new();
        for _ in 0..3 {
            app.update();
            interactions.extend(messages::<InteractIntent>(&app));
        }
        assert_eq!(interactions.len(), 1);
        assert_eq!(interactions[0].target, Some(near));
    }

    #[test]
    fn space_with_a_selected_monster_attacks_it() {
        use crate::core::messages::{AttackIntent, AttackTarget};
        let mut app = app();
        let player = player(&mut app);
        let monster = app
            .world_mut()
            .spawn((Transform::from_xyz(4.0, 0.0, 4.0), Faction::Hostile))
            .id();
        app.world_mut().write_message(api::SelectIntent {
            player,
            target: Some(monster),
        });
        app.update();
        app.world_mut().write_message(api::QuickInteractIntent {
            player,
            attack_nearest: false,
        });
        app.update();
        let attacks: Vec<AttackIntent> = messages(&app);
        assert_eq!(attacks.len(), 1);
        assert_eq!(attacks[0].target, AttackTarget::Entity(monster));
    }

    #[test]
    fn an_idle_player_who_is_hit_fights_back() {
        use crate::combat::api::AttackOrder;
        use crate::core::components::Dead;
        use crate::core::messages::{AttackIntent, AttackTarget, DamageDealt, DamageKind};
        let mut app = app();
        let player = player(&mut app);
        let goblin = app
            .world_mut()
            .spawn((Transform::from_xyz(4.0, 0.0, 4.0), Faction::Hostile))
            .id();
        // The goblin hits the player; returns the attacks the player was ordered to make.
        let hit = |app: &mut App, kind| {
            app.world_mut().write_message(DamageDealt {
                source: Some(goblin),
                target: player,
                amount: 3.0,
                kind,
            });
            app.update();
            messages::<AttackIntent>(app)
        };

        // Idle: attack the goblin, and select it.
        let attacks = hit(&mut app, DamageKind::Attack);
        assert_eq!(attacks.len(), 1);
        assert_eq!(attacks[0].attacker, player);
        assert_eq!(attacks[0].target, AttackTarget::Entity(goblin));
        assert_eq!(
            app.world().get::<api::Selection>(player),
            Some(&api::Selection { target: goblin })
        );

        // A poison tick isn't a hit.
        assert!(hit(&mut app, DamageKind::Status).is_empty());

        // Already attacking (something else): keep at it.
        app.world_mut()
            .entity_mut(player)
            .insert(AttackOrder::new(AttackTarget::Point(Vec3::X)));
        assert!(hit(&mut app, DamageKind::Attack).is_empty());
        app.world_mut().entity_mut(player).remove::<AttackOrder>();

        // Walking somewhere: the walk goes on.
        let destination = app
            .world()
            .resource::<FloorGrid>()
            .world_pos(FloorGrid::lattice_id(6, 0, 5));
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination,
        });
        app.update();
        assert!(app.world().get::<WalkPath>(player).unwrap().is_walking());
        assert!(hit(&mut app, DamageKind::Attack).is_empty());
        app.world_mut().get_mut::<WalkPath>(player).unwrap().clear();

        // Downed players never fight back.
        app.world_mut().entity_mut(player).insert(Dead);
        assert!(hit(&mut app, DamageKind::Attack).is_empty());
    }

    #[test]
    fn the_selection_clears_when_the_target_goes_or_the_floor_changes() {
        let mut app = app();
        let player = player(&mut app);
        let select = |app: &mut App, target| {
            app.world_mut().write_message(api::SelectIntent {
                player,
                target: Some(target),
            });
            app.update();
            assert!(app.world().get::<api::Selection>(player).is_some());
        };
        // The thing is picked up (despawned).
        let (chest, _) = spawn_chest(&mut app, 0, 3);
        select(&mut app, chest);
        app.world_mut().despawn(chest);
        app.update();
        assert!(app.world().get::<api::Selection>(player).is_none());
        // A new floor.
        let (chest, _) = spawn_chest(&mut app, 0, 3);
        select(&mut app, chest);
        app.world_mut().write_message(FloorGenerated { depth: 1 });
        app.update();
        assert!(app.world().get::<api::Selection>(player).is_none());
        // Ground (or Esc) clears; plain ground entities can't be selected either.
        select(&mut app, chest);
        let ground = app.world_mut().spawn(Transform::default()).id();
        app.world_mut().write_message(api::SelectIntent {
            player,
            target: Some(ground),
        });
        app.update();
        assert!(app.world().get::<api::Selection>(player).is_none());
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

    // --- Dodging (task 36). The player is a Wanderer: a human, who rolls 3 m in 0.45 s.

    fn dodge(app: &mut App, player: Entity, direction: Vec3) {
        app.world_mut().write_message(api::DodgeIntent {
            entity: player,
            direction,
        });
    }

    fn position(app: &App, player: Entity) -> Vec3 {
        app.world().get::<Transform>(player).unwrap().translation
    }

    /// Runs `ticks` fixed steps and collects the dodge messages.
    fn run_ticks(app: &mut App, ticks: usize) -> (Vec<api::DodgeStarted>, Vec<api::DodgeRefused>) {
        let (mut started, mut refused) = (Vec::new(), Vec::new());
        for _ in 0..ticks {
            app.update();
            started.extend(messages::<api::DodgeStarted>(app));
            refused.extend(messages::<api::DodgeRefused>(app));
        }
        (started, refused)
    }

    #[test]
    fn a_roll_goes_its_distance_in_its_time_then_cools_down() {
        let mut app = app();
        let player = player(&mut app);
        let roll = app.world().get::<api::Dodger>(player).unwrap().0;
        assert_eq!(roll, api::DodgeMove::DEFAULT);
        let start = position(&app, player);
        // Up the open first column (z grows), far from the wall.
        dodge(&mut app, player, Vec3::Z);
        let (started, _) = run_ticks(&mut app, 2);
        assert_eq!(started.len(), 1);
        assert!(app.world().get::<api::Dodging>(player).is_some());
        run_ticks(&mut app, 60);
        assert!(app.world().get::<api::Dodging>(player).is_none(), "over");
        let moved = position(&app, player) - start;
        assert!(
            (moved.length() - roll.distance).abs() < 0.1,
            "moved {moved}"
        );
        assert!(moved.normalize().dot(Vec3::Z) > 0.99);

        // About a second after it started: still cooling down, so nothing happens.
        let before = position(&app, player);
        dodge(&mut app, player, Vec3::NEG_Z);
        let (started, refused) = run_ticks(&mut app, 2);
        assert!(started.is_empty());
        assert_eq!(refused[0].reason, api::DodgeRefusal::CoolingDown);
        assert_eq!(position(&app, player), before);
        // After the cooldown it works again.
        run_ticks(&mut app, 30);
        let cooldown = app.world().get::<api::DodgeCooldown>(player).unwrap();
        assert!(cooldown.is_ready());
        dodge(&mut app, player, Vec3::NEG_Z);
        let (started, _) = run_ticks(&mut app, 2);
        assert_eq!(started.len(), 1);
    }

    #[test]
    fn a_roll_stops_at_a_wall() {
        let mut app = app();
        let player = player(&mut app);
        // Towards the wall in column 2: the roll ends on column 1 (2 m), never in the wall.
        dodge(&mut app, player, Vec3::X);
        for _ in 0..60 {
            app.update();
            let at = position(&app, player);
            let grid = app.world().resource::<FloorGrid>();
            assert!(at.x <= grid.world_pos(FloorGrid::lattice_id(6, 1, 0)).x + 1e-3);
        }
        let grid = app.world().resource::<FloorGrid>();
        let next_to_wall = grid.world_pos(FloorGrid::lattice_id(6, 1, 0));
        assert!(position(&app, player).distance(next_to_wall) < 1e-3);
    }

    #[test]
    fn a_roll_replaces_the_walk_and_is_faster() {
        let mut app = app();
        let player = player(&mut app);
        let grid = app.world().resource::<FloorGrid>().clone();
        app.world_mut().write_message(MoveToIntent {
            entity: player,
            destination: grid.world_pos(FloorGrid::lattice_id(6, 0, 5)),
        });
        run_ticks(&mut app, 5);
        // Dodge sideways: the walk up the column is forgotten.
        dodge(&mut app, player, Vec3::X);
        let mut fastest: f32 = 0.0;
        for _ in 0..20 {
            app.update();
            let speed = app.world().get::<Velocity>(player).unwrap().0.length();
            fastest = fastest.max(speed);
        }
        assert!(fastest > 5.0, "rolls faster than walking: {fastest}");
        run_ticks(&mut app, 120);
        let walk = app.world().get::<WalkPath>(player).unwrap();
        assert!(!walk.is_walking());
        assert!(position(&app, player).z < 1.5, "didn't walk on");
    }

    #[test]
    fn no_dodging_when_carrying_too_much() {
        let mut app = app();
        let player = player(&mut app);
        app.world_mut()
            .entity_mut(player)
            .insert(crate::inventory::api::Encumbered);
        let start = position(&app, player);
        dodge(&mut app, player, Vec3::Z);
        let (started, refused) = run_ticks(&mut app, 30);
        assert!(started.is_empty());
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].reason, api::DodgeRefusal::Encumbered);
        assert_eq!(position(&app, player), start);
    }

    #[test]
    fn dodge_intents_are_per_player() {
        let mut app = app();
        let first = player(&mut app);
        // A second player (as local co-op will spawn), one column over.
        let grid = app.world().resource::<FloorGrid>().clone();
        let at = grid.world_pos(FloorGrid::lattice_id(6, 0, 2));
        let second = app
            .world_mut()
            .spawn((
                Player,
                crate::core::components::Race(crate::content::races::AVIAN),
                crate::core::components::MoveSpeed(4.0),
                Transform::from_translation(at),
                FloorPos(FloorGrid::lattice_id(6, 0, 2)),
            ))
            .id();
        app.update();
        let dash = app.world().get::<api::Dodger>(second).unwrap().0;
        assert_eq!(dash.kind, api::DodgeKind::Dash);
        let first_at = position(&app, first);
        dodge(&mut app, second, Vec3::Z);
        let (started, _) = run_ticks(&mut app, 60);
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].entity, second);
        assert_eq!(position(&app, first), first_at);
        assert!(position(&app, second).distance(at) > 3.0);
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
