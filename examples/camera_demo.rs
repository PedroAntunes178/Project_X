//! Co-op camera demo (task 34): the shared view that splits when the players walk apart.
//!
//! The whole game runs, but nobody needs to hold a controller: the demo plugs in pretend
//! controllers, joins them at character select, starts the run, and then keeps walking every
//! player but Player 1 to the far side of the hub and back again. Watch the shared view zoom out,
//! split (a turning line with two players, wedges or strips with three or four) and merge again.
//! The keyboard and mouse still drive Player 1.
//!
//! ```text
//! cargo run --example camera_demo                        # two players
//! PLAYERS=4 cargo run --example camera_demo              # three or four
//! TOGETHER=1 PLAYERS=3 cargo run --example camera_demo   # Players 2 and 3 walk together
//! ```
//!
//! It uses its own save folder in the system's temp folder, so your profiles and saves are safe.

use bevy::prelude::*;
use project_x::GamePlugin;
use project_x::core::components::Player;
use project_x::core::grid::FloorGrid;
use project_x::core::messages::MoveToIntent;
use project_x::core::party::PlayerSlot;
use project_x::core::states::AppState;

fn main() {
    // Never touch the real saves (set before the game reads it, on this single thread).
    let saves = std::env::temp_dir().join("project_x_camera_demo");
    // SAFETY: nothing else runs yet, so no other thread reads the environment.
    unsafe { std::env::set_var("PROJECT_X_SAVE_DIR", saves) };
    let players: usize = std::env::var("PLAYERS")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(2)
        .clamp(2, 4);
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Co-op camera demo".into(),
                resolution: (1400, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(GamePlugin)
        .insert_resource(Script {
            pads: players - 1,
            ..default()
        })
        // After Bevy has read this frame's input, so our pretend presses count.
        .add_systems(PreUpdate, join_and_start.after(bevy::input::InputSystems))
        .add_systems(
            Update,
            walk_apart_and_back.run_if(in_state(AppState::InRun)),
        )
        .run();
}

/// Marks the pretend controllers.
#[derive(Component)]
struct DemoPad;

#[derive(Resource, Default)]
struct Script {
    /// How many pretend controllers to plug in.
    pads: usize,
    /// Frames since the app started.
    frame: u32,
    /// Seconds since the players last turned around, and whether they are walking away.
    timer: f32,
    away: bool,
}

/// Character select: plug in the controllers, join (Start), ready (A), start (Enter).
fn join_and_start(
    mut commands: Commands,
    mut script: ResMut<Script>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut pads: Query<&mut Gamepad, With<DemoPad>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    script.frame += 1;
    let frame = script.frame;
    if *state.get() == AppState::InRun {
        return;
    }
    let mut press = |button: GamepadButton| {
        for mut pad in &mut pads {
            pad.digital_mut().press(button);
        }
    };
    match frame {
        20 => next.set(AppState::CharacterSelect),
        30 => {
            for _ in 0..script.pads {
                commands.spawn((DemoPad, Gamepad::default()));
            }
        }
        70 => press(GamepadButton::Start),
        100 => press(GamepadButton::DPadRight),
        150 => press(GamepadButton::South),
        210 => keys.press(KeyCode::Enter),
        _ => {}
    }
    // Release everything on the next frame, like a quick tap.
    if frame.is_multiple_of(2) {
        for mut pad in &mut pads {
            for button in [
                GamepadButton::Start,
                GamepadButton::DPadRight,
                GamepadButton::South,
            ] {
                pad.digital_mut().release(button);
            }
        }
        keys.release_all();
    }
}

/// Every 12 seconds the other players turn around: off to the far edges of the floor, each in
/// another direction, or back to Player 1.
fn walk_apart_and_back(
    time: Res<Time>,
    mut script: ResMut<Script>,
    grid: Option<Res<FloorGrid>>,
    players: Query<(Entity, &Transform, &PlayerSlot), With<Player>>,
    mut moves: MessageWriter<MoveToIntent>,
) {
    const TURN_EVERY: f32 = 12.0;
    script.timer += time.delta_secs();
    if script.timer < TURN_EVERY {
        return;
    }
    let (Some(grid), Some((_, first, _))) = (grid, players.iter().find(|(.., s)| s.0 == 0)) else {
        return;
    };
    script.timer = 0.0;
    script.away = !script.away;
    let home = first.translation;
    let directions = [Vec3::X, Vec3::Z, Vec3::NEG_X - Vec3::Z];
    for (entity, _, slot) in &players {
        if slot.0 == 0 {
            continue;
        }
        let destination = if script.away {
            // The walkable point farthest from Player 1 in this player's direction.
            // TOGETHER: Player 3 goes where Player 2 goes, so the screen splits in two, not three.
            let together = std::env::var("TOGETHER").is_ok() && slot.0 == 2;
            let pick = if together { 0 } else { slot.0 as usize - 1 };
            let direction = directions[pick % directions.len()];
            grid.ids()
                .filter(|id| grid.is_walkable(*id))
                .map(|id| grid.world_pos(id))
                .max_by(|a, b| {
                    (*a - home)
                        .dot(direction)
                        .total_cmp(&(*b - home).dot(direction))
                })
                .unwrap_or(home)
        } else {
            home
        };
        moves.write(MoveToIntent {
            entity,
            destination,
        });
    }
}
