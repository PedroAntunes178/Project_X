//! Co-op: whose window is this?
//!
//! A window (inventory, shop, dialogue, crafting, map...) stops the game for everyone, and opens
//! in the middle of the screen as in single-player. So everyone can tell whose it is, a banner
//! at the top names its owner ("P2 · Orc Raider · Shop") in that player's colour.
//!
//! The inventory knows its owner (`WindowOwner`). Windows from other modules don't, so
//! [`claim_window_owners`] gives every new co-op window without one an owner: the player who just
//! interacted with something (a merchant, an NPC, a station all open on an `InteractIntent`), or
//! else the player on the device used last (the map key, the bug report key). Only the owner's
//! device then drives the window (`widgets::keyboard_navigation`, `gamepad.rs`).

use bevy::prelude::*;

use crate::core::components::{ModalWindow, Player};
use crate::core::input::{InputDevice, LastInput};
use crate::core::messages::InteractIntent;
use crate::core::monsters::CharacterDef;
use crate::core::party::{ControlledBy, PlayerSlot, PlaysCharacter, WindowOwner};
use crate::core::registry::Registry;
use crate::core::states::{AppState, GameMode};

use super::theme;

/// An interaction this recent (real seconds) opened the window that just appeared.
const INTERACTION_OPENS_WINDOW_SECS: f64 = 1.5;

/// Above every window.
const BANNER_Z: GlobalZIndex = GlobalZIndex(2_500);

/// The banner naming the owner of the open window.
#[derive(Component, Debug)]
pub struct WindowOwnerBanner;

/// The banner's text.
#[derive(Component, Debug)]
pub struct WindowOwnerText;

/// The last player who interacted with something, and when (real seconds).
#[derive(Resource, Debug, Default)]
pub struct LastInteraction(Option<(Entity, f64)>);

/// Gives co-op windows without a `WindowOwner` one (see the module docs).
#[allow(clippy::too_many_arguments)]
pub fn claim_window_owners(
    mut commands: Commands,
    mode: Res<GameMode>,
    time: Res<Time<Real>>,
    last_input: Option<Res<LastInput>>,
    mut interactions: MessageReader<InteractIntent>,
    mut last: ResMut<LastInteraction>,
    new_windows: Query<Entity, (Added<ModalWindow>, Without<WindowOwner>)>,
    players: Query<(Entity, Option<&ControlledBy>), With<Player>>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(interaction) = interactions.read().last() {
        last.0 = Some((interaction.actor, now));
    }
    if *mode != GameMode::Coop {
        return;
    }
    for window in &new_windows {
        let interacted = last
            .0
            .filter(|(player, at)| {
                now - at <= INTERACTION_OPENS_WINDOW_SECS && players.contains(*player)
            })
            .map(|(player, _)| player);
        let by_device = || {
            let last_input = last_input.as_deref().copied().unwrap_or_default();
            players
                .iter()
                .filter(|(_, device)| {
                    let device = device.map(|d| d.0);
                    match (last_input.device, last_input.gamepad) {
                        (InputDevice::Gamepad, Some(pad)) => device.is_none_or(|d| d.uses_pad(pad)),
                        _ => device.is_none_or(|d| d.uses_keyboard()),
                    }
                })
                .map(|(player, _)| player)
                .min()
        };
        if let Some(owner) = interacted.or_else(by_device) {
            commands.entity(window).insert(WindowOwner(owner));
        }
    }
}

/// "Inventory window" → "Inventory": what kind of window a root `Name` says it is.
pub fn window_kind(name: &str) -> &str {
    name.strip_suffix(" window").unwrap_or(name)
}

/// Shows the banner while a co-op window is open, naming its owner.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show_window_owner(
    mut commands: Commands,
    mode: Res<GameMode>,
    characters: Res<Registry<CharacterDef>>,
    windows: Query<(&WindowOwner, Option<&Name>), With<ModalWindow>>,
    players: Query<(&PlayerSlot, Option<&PlaysCharacter>)>,
    banners: Query<Entity, With<WindowOwnerBanner>>,
    mut texts: Query<(&mut Text, &mut TextColor), With<WindowOwnerText>>,
) {
    // The newest window is on top; any open one will do, there is one at a time.
    let owner = windows
        .iter()
        .filter_map(|(owner, name)| Some((players.get(owner.0).ok()?, name)))
        .last();
    let Some(((slot, character), name)) = owner.filter(|_| *mode == GameMode::Coop) else {
        for banner in &banners {
            commands.entity(banner).despawn();
        }
        return;
    };
    let character = character
        .and_then(|c| characters.get(c.0))
        .map_or("", |c| c.name);
    let mut label = format!("P{} · {character}", slot.0 + 1);
    if let Some(name) = name {
        label = format!("{label} · {}", window_kind(name.as_str()));
    }
    if let Ok((mut text, mut color)) = texts.single_mut() {
        if text.0 != label {
            text.0 = label;
        }
        color.set_if_neq(TextColor(slot.color()));
        return;
    }
    if !banners.is_empty() {
        return; // spawned this frame; its text arrives next frame
    }
    commands.spawn((
        Name::new("Window owner banner"),
        WindowOwnerBanner,
        BANNER_Z,
        DespawnOnExit(AppState::InRun),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                padding: UiRect::axes(px(14), px(6)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.85)),
            Pickable::IGNORE,
            children![(
                WindowOwnerText,
                theme::text(label, 20.0, slot.color()),
                Pickable::IGNORE,
            )],
        )],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_names_become_kinds() {
        assert_eq!(window_kind("Inventory window"), "Inventory");
        assert_eq!(window_kind("Full map"), "Full map");
    }
}
