//! Joining at character select (local co-op, task 33).
//!
//! The character select screen starts with one *seat*: Player 1 on any device, picking with the
//! mouse, the keyboard or any controller exactly as before co-op existed ("Begin" starts the
//! run). Then:
//! - **Joining:** Start on a controller that isn't Player 1's (or J on the keyboard, when
//!   Player 1 plays on a controller) adds a seat for that device, up to four. Player 1 keeps the
//!   device they used last, and from now on every seat has its own device.
//! - **Picking (co-op):** each player moves their own cursor over the character cards
//!   (left / right on their D-pad, stick, arrow keys or A / D) and confirms with A (Enter or
//!   Space on the keyboard; the mouse can also click a card's button). The run starts once every
//!   seat is ready.
//! - **Leaving:** B (Esc or Backspace) un-readies; pressed again, the player leaves. Player 1
//!   backing out returns to the main menu.
//!
//! When the run starts the seats become the `core::party::Party`, which the `player` module
//! spawns from (one character per seat, each driven by its own device).

use bevy::prelude::*;

use crate::core::ids::CharacterId;
use crate::core::input::{InputDevice, LastInput};
use crate::core::monsters::CharacterDef;
use crate::core::party::{MAX_PLAYERS, Party, PartyMember, PlayerDevice, PlayerSlot};
use crate::core::registry::Registry;
use crate::core::settings::{PAD_BACK, PAD_CONFIRM, PAD_PAUSE};
use crate::core::states::{AppState, RunState};

use super::theme;
use super::widgets::{
    ButtonActivated, Highlighted, NavDirection, NavRoot, UiAction, pad_direction,
};

/// The keyboard joins with this key (Enter and Space are the menus' confirm keys).
pub const KEYBOARD_JOIN: KeyCode = KeyCode::KeyJ;

/// Hold a direction this long before the cursor starts repeating, then repeat this often.
const REPEAT_DELAY: f64 = 0.4;
const REPEAT_EVERY: f64 = 0.15;

/// One player at character select.
#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    pub device: PlayerDevice,
    /// Index of the character card the cursor is on.
    pub cursor: usize,
    pub ready: bool,
    /// Controller cursor repeat: the direction held and when it moves next.
    held: Option<NavDirection>,
    next_at: f64,
}

impl Seat {
    fn new(device: PlayerDevice, cursor: usize) -> Self {
        Self {
            device,
            cursor,
            ready: false,
            held: None,
            next_at: 0.0,
        }
    }
}

/// Who has joined at character select, in slot order (seat 0 is Player 1).
#[derive(Resource, Debug, Clone, Default)]
pub struct Lobby {
    pub seats: Vec<Seat>,
}

impl Lobby {
    pub fn is_coop(&self) -> bool {
        self.seats.len() >= 2
    }

    fn uses(&self, device: PlayerDevice) -> bool {
        self.seats.iter().any(|seat| seat.device == device)
    }
}

/// The character select root (its `NavRoot` is taken away in co-op: each player then moves
/// their own cursor instead of the shared highlight).
#[derive(Component, Debug)]
pub struct CharacterSelectRoot;

/// A character card, by its place in the registry.
#[derive(Component, Debug)]
pub struct CharacterCard(pub usize);

/// The row of "P1 P2" tags on top of a card.
#[derive(Component, Debug)]
pub struct CardMarks(pub usize);

/// The bar under the cards listing who has joined, and how to join.
#[derive(Component, Debug)]
pub struct PartyBar;

/// Entering character select: one seat (Player 1, any device), no party yet.
pub fn reset_lobby(mut commands: Commands, mut party: ResMut<Party>) {
    commands.insert_resource(Lobby {
        seats: vec![Seat::new(PlayerDevice::Any, 0)],
    });
    party.members.clear();
}

/// A device that presses its join button joins. While Player 1 plays alone on any device,
/// they keep the device they used last (`LastInput`, which a join press doesn't count for:
/// see [`solo_device`]).
#[allow(clippy::too_many_arguments)]
pub fn join_lobby(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<(Entity, &Gamepad)>,
    last: Res<LastInput>,
    characters: Res<Registry<CharacterDef>>,
    mut solo: Local<Option<PlayerDevice>>,
    mut lobby: ResMut<Lobby>,
) {
    // What Player 1 uses while alone. `LastInput` already counts this frame's presses, so the
    // join press itself would look like Player 1 picking up the joining controller: we remember
    // the device from the frames before instead.
    let join_presses: Vec<PlayerDevice> = gamepads
        .iter()
        .filter(|(_, pad)| pad.just_pressed(PAD_PAUSE))
        .map(|(entity, _)| PlayerDevice::Gamepad(entity))
        .chain(
            keys.just_pressed(KEYBOARD_JOIN)
                .then_some(PlayerDevice::KeyboardMouse),
        )
        .collect();
    let player_one = solo.unwrap_or(PlayerDevice::KeyboardMouse);
    for device in join_presses {
        if lobby.seats.len() >= MAX_PLAYERS || lobby.uses(device) {
            continue;
        }
        if lobby.seats.len() == 1 && lobby.seats[0].device == PlayerDevice::Any {
            if device == player_one {
                continue; // Player 1 pressing their own join button
            }
            lobby.seats[0].device = player_one;
        }
        let cursor = lobby.seats.len() % characters.len().max(1);
        info!(
            "{} joined on {}",
            PlayerSlot(lobby.seats.len() as u8).label(),
            device.label()
        );
        lobby.seats.push(Seat::new(device, cursor));
    }
    *solo = Some(solo_device(&last));
}

/// The device a lone Player 1 is using, from `LastInput`.
fn solo_device(last: &LastInput) -> PlayerDevice {
    match (last.device, last.gamepad) {
        (InputDevice::Gamepad, Some(pad)) => PlayerDevice::Gamepad(pad),
        _ => PlayerDevice::KeyboardMouse,
    }
}

/// What one device did this frame at character select (co-op).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct SeatInput {
    step: i32,
    confirm: bool,
    back: bool,
}

/// Co-op picking: every seat moves its cursor, readies and leaves with its own device. Clicking
/// a card's button picks for the keyboard player. Starts the run once everyone is ready.
#[allow(clippy::too_many_arguments)]
pub fn drive_lobby(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    gamepads: Query<(Entity, &Gamepad)>,
    characters: Res<Registry<CharacterDef>>,
    mut activated: MessageReader<ButtonActivated>,
    roots: Query<Entity, With<CharacterSelectRoot>>,
    highlighted: Query<Entity, With<Highlighted>>,
    run: Option<ResMut<RunState>>,
    mut party: ResMut<Party>,
    mut lobby: ResMut<Lobby>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let count = characters.len();
    let ids: Vec<CharacterId> = characters.iter().map(|c| c.id).collect();
    if count == 0 {
        return;
    }
    // Solo: the shared highlight and the "Begin" buttons, exactly as before.
    if !lobby.is_coop() {
        for root in &roots {
            commands.entity(root).insert(NavRoot {
                layer: super::widgets::LAYER_MENU,
            });
        }
        for ButtonActivated { action, .. } in activated.read() {
            match action {
                UiAction::PickCharacter(character) => {
                    start_run(
                        vec![(*character, lobby.seats[0].device)],
                        run,
                        &mut party,
                        &mut next_state,
                    );
                    return;
                }
                UiAction::ToMainMenu => next_state.set(AppState::MainMenu),
                _ => {}
            }
        }
        if keys.just_pressed(KeyCode::Escape) {
            next_state.set(AppState::MainMenu);
        }
        return;
    }

    // Co-op: no shared highlight (two controllers would fight over it).
    for root in &roots {
        commands.entity(root).remove::<NavRoot>();
    }
    for button in &highlighted {
        commands.entity(button).remove::<Highlighted>();
    }
    let now = time.elapsed_secs_f64();
    let mut leaving = Vec::new();
    // Mouse clicks on a card's button: the keyboard player's pick.
    let mut clicked = None;
    for ButtonActivated { action, .. } in activated.read() {
        match action {
            UiAction::PickCharacter(character) => clicked = Some(*character),
            UiAction::ToMainMenu => next_state.set(AppState::MainMenu),
            _ => {}
        }
    }
    for (index, seat) in lobby.seats.iter_mut().enumerate() {
        let input = match seat.device {
            PlayerDevice::Gamepad(pad) => match gamepads.get(pad) {
                Ok((_, gamepad)) => pad_seat_input(seat, gamepad, now),
                Err(_) => SeatInput {
                    back: index > 0, // unplugged: that player leaves
                    ..default()
                },
            },
            _ => keyboard_seat_input(&keys),
        };
        if seat.device.uses_keyboard()
            && let Some(character) = clicked
            && let Some(at) = ids.iter().position(|id| *id == character)
        {
            seat.cursor = at;
            seat.ready = true;
        }
        if !seat.ready && input.step != 0 {
            seat.cursor = (seat.cursor as i32 + input.step).rem_euclid(count as i32) as usize;
        }
        if input.confirm {
            seat.ready = !seat.ready;
        }
        if input.back {
            if seat.ready {
                seat.ready = false;
            } else if index == 0 {
                next_state.set(AppState::MainMenu);
            } else {
                leaving.push(index);
            }
        }
    }
    for index in leaving.into_iter().rev() {
        info!("{} left", PlayerSlot(index as u8).label());
        lobby.seats.remove(index);
    }
    // Back to one player: they get every device again.
    if lobby.seats.len() == 1 {
        lobby.seats[0].device = PlayerDevice::Any;
        lobby.seats[0].ready = false;
    }
    if lobby.is_coop() && lobby.seats.iter().all(|seat| seat.ready) {
        let members = lobby
            .seats
            .iter()
            .map(|seat| (ids[seat.cursor.min(count - 1)], seat.device))
            .collect();
        start_run(members, run, &mut party, &mut next_state);
    }
}

/// A controller seat: D-pad / stick steps (with repeat), A confirms, B goes back.
fn pad_seat_input(seat: &mut Seat, gamepad: &Gamepad, now: f64) -> SeatInput {
    let held =
        pad_direction(gamepad).filter(|d| matches!(d, NavDirection::Left | NavDirection::Right));
    let moved = match held {
        Some(direction) if seat.held != Some(direction) => {
            seat.next_at = now + REPEAT_DELAY;
            Some(direction)
        }
        Some(direction) if now >= seat.next_at => {
            seat.next_at = now + REPEAT_EVERY;
            Some(direction)
        }
        _ => None,
    };
    seat.held = held;
    SeatInput {
        step: match moved {
            Some(NavDirection::Left) => -1,
            Some(NavDirection::Right) => 1,
            _ => 0,
        },
        confirm: gamepad.just_pressed(PAD_CONFIRM),
        back: gamepad.just_pressed(PAD_BACK),
    }
}

/// The keyboard seat: arrows or A / D step, Enter or Space confirms, Esc or Backspace goes back.
fn keyboard_seat_input(keys: &ButtonInput<KeyCode>) -> SeatInput {
    let left = keys.any_just_pressed([KeyCode::ArrowLeft, KeyCode::KeyA]);
    let right = keys.any_just_pressed([KeyCode::ArrowRight, KeyCode::KeyD]);
    SeatInput {
        step: i32::from(right) - i32::from(left),
        confirm: keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]),
        back: keys.any_just_pressed([KeyCode::Escape, KeyCode::Backspace]),
    }
}

/// The seats become the run's `Party`; Player 1's character is also `RunState::character`.
fn start_run(
    members: Vec<(CharacterId, PlayerDevice)>,
    run: Option<ResMut<RunState>>,
    party: &mut Party,
    next_state: &mut NextState<AppState>,
) {
    if let (Some(mut run), Some((first, _))) = (run, members.first()) {
        run.character = *first;
    }
    party.members = members
        .into_iter()
        .map(|(character, device)| PartyMember { character, device })
        .collect();
    next_state.set(AppState::InRun);
}

/// Shows each player's cursor (coloured "P1" tags on the card, the card's border in the colour
/// of the first player on it) and the party bar. Rebuilt when the lobby changes.
#[allow(clippy::type_complexity)]
pub fn show_lobby(
    mut commands: Commands,
    lobby: Res<Lobby>,
    characters: Res<Registry<CharacterDef>>,
    marks: Query<(Entity, &CardMarks)>,
    mut cards: Query<(&CharacterCard, &mut BorderColor)>,
    bars: Query<Entity, With<PartyBar>>,
    added: Query<(), Added<PartyBar>>,
) {
    if !lobby.is_changed() && added.is_empty() {
        return;
    }
    let coop = lobby.is_coop();
    for (entity, CardMarks(card)) in &marks {
        commands.entity(entity).despawn_children();
        if !coop {
            continue;
        }
        for (index, seat) in lobby.seats.iter().enumerate() {
            if seat.cursor != *card {
                continue;
            }
            let slot = PlayerSlot(index as u8);
            let label = if seat.ready {
                // Plain text: the UI font (Fira Mono) has no check mark glyph.
                format!("P{} ready", index + 1)
            } else {
                format!("P{}", index + 1)
            };
            commands.entity(entity).with_child((
                Node {
                    padding: UiRect::axes(px(6), px(1)),
                    border_radius: BorderRadius::all(px(4)),
                    ..default()
                },
                BackgroundColor(slot.color().with_alpha(0.85)),
                children![theme::text(label, 14.0, theme::MENU_BACKGROUND)],
            ));
        }
    }
    for (CharacterCard(card), mut border) in &mut cards {
        let first = lobby
            .seats
            .iter()
            .position(|seat| seat.cursor == *card)
            .filter(|_| coop);
        *border = BorderColor::all(match first {
            Some(index) => PlayerSlot(index as u8).color(),
            None => theme::BORDER,
        });
    }
    for bar in &bars {
        commands.entity(bar).despawn_children();
        for (index, seat) in lobby.seats.iter().enumerate() {
            let slot = PlayerSlot(index as u8);
            let name = characters.iter().nth(seat.cursor).map_or("", |c| c.name);
            let text = if coop {
                let state = if seat.ready { "ready" } else { "choosing" };
                format!(
                    "{}  {}  {name} ({state})",
                    slot.label(),
                    seat.device.label()
                )
            } else {
                slot.label()
            };
            commands
                .entity(bar)
                .with_child(theme::text(text, 16.0, slot.color()));
        }
        let hint = join_hint(&lobby);
        commands
            .entity(bar)
            .with_child(theme::text(hint, 14.0, theme::TEXT_DIM));
    }
}

/// "Another controller: press Start to join", and what co-op players press.
fn join_hint(lobby: &Lobby) -> String {
    let mut parts = Vec::new();
    if lobby.seats.len() < MAX_PLAYERS {
        let keyboard_free = !lobby
            .seats
            .iter()
            .any(|seat| seat.device.uses_keyboard() && seat.device != PlayerDevice::Any)
            && lobby.is_coop();
        parts.push(if keyboard_free {
            "Another player: Start on a controller, or J on the keyboard, to join".to_string()
        } else {
            "Another player: press Start on a controller to join (J on the keyboard)".to_string()
        });
    }
    if lobby.is_coop() {
        parts.push("Left / right: choose   A or Enter: ready   B or Esc: back / leave".to_string());
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_seat_reads_arrows_and_confirm() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ArrowRight);
        keys.press(KeyCode::Enter);
        let input = keyboard_seat_input(&keys);
        assert_eq!(input.step, 1);
        assert!(input.confirm);
        assert!(!input.back);
    }

    #[test]
    fn a_lone_player_keeps_the_device_they_used_last() {
        let pad = Entity::from_raw_u32(9).unwrap();
        let last = LastInput {
            device: InputDevice::Gamepad,
            gamepad: Some(pad),
        };
        assert_eq!(solo_device(&last), PlayerDevice::Gamepad(pad));
        assert_eq!(
            solo_device(&LastInput::default()),
            PlayerDevice::KeyboardMouse
        );
    }
}
