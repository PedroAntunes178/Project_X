//! Local co-op: who plays, with which character, on which input device (task 33).
//!
//! - [`Party`] is the roster chosen at character select (one [`PartyMember`] per player). The
//!   `player` module spawns one player entity per member when the run starts.
//! - Every player entity carries a [`PlayerSlot`] (Player 1, 2, 3 or 4: stable for the whole
//!   run, decides the HUD corner, colour and save order) and a [`ControlledBy`] (the device
//!   whose input becomes that player's intents).
//! - [`GameMode`] follows the party: co-op as soon as it has two members (see
//!   [`sync_game_mode`]).
//!
//! Input systems write intents only for the players whose device produced the input
//! ([`PlayerDevice::uses_keyboard`], [`PlayerDevice::uses_pad`]); gameplay never looks at
//! devices. An online player later would simply be another kind of `PlayerDevice` whose intents
//! arrive over the network.

use bevy::prelude::*;

use super::ids::CharacterId;
use super::states::GameMode;

/// At most this many players on one machine.
pub const MAX_PLAYERS: usize = 4;

/// The device that drives a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum PlayerDevice {
    /// Single-player: the keyboard, the mouse *and* every controller (whichever was used last
    /// wins, as before co-op existed).
    Any,
    /// The keyboard and the mouse (the mouse always belongs to the keyboard player).
    KeyboardMouse,
    /// One controller (Bevy represents each connected controller as an entity).
    Gamepad(Entity),
    /// Nobody yet: a continued co-op run, or this player's controller was unplugged. The next
    /// device that isn't driving anyone and presses a button takes this player (the `player`
    /// module does it).
    Unclaimed,
}

impl PlayerDevice {
    /// Do keyboard keys and mouse clicks drive this player?
    pub fn uses_keyboard(self) -> bool {
        matches!(self, PlayerDevice::Any | PlayerDevice::KeyboardMouse)
    }

    /// Does the controller `pad` drive this player?
    pub fn uses_pad(self, pad: Entity) -> bool {
        match self {
            PlayerDevice::Any => true,
            PlayerDevice::Gamepad(own) => own == pad,
            PlayerDevice::KeyboardMouse | PlayerDevice::Unclaimed => false,
        }
    }

    /// The one controller of this player, if they play on one (not for `Any`).
    pub fn pad(self) -> Option<Entity> {
        match self {
            PlayerDevice::Gamepad(pad) => Some(pad),
            _ => None,
        }
    }

    /// Short name for the UI ("Keyboard & mouse", "Controller").
    pub fn label(self) -> &'static str {
        match self {
            PlayerDevice::Any => "Any device",
            PlayerDevice::KeyboardMouse => "Keyboard & mouse",
            PlayerDevice::Gamepad(_) => "Controller",
            PlayerDevice::Unclaimed => "Press any button",
        }
    }
}

/// Which player this is: 0 = Player 1. On every player entity, stable for the whole run.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct PlayerSlot(pub u8);

impl PlayerSlot {
    /// "Player 1" for slot 0.
    pub fn label(self) -> String {
        format!("Player {}", self.0 + 1)
    }

    /// Each player's colour (HUD header, selection ring, character select cursor).
    pub fn color(self) -> Color {
        match self.0 {
            0 => Color::srgb(0.95, 0.78, 0.30), // gold
            1 => Color::srgb(0.35, 0.70, 1.00), // blue
            2 => Color::srgb(0.45, 0.88, 0.45), // green
            _ => Color::srgb(0.92, 0.45, 0.85), // pink
        }
    }
}

/// The device driving this player entity (see [`PlayerDevice`]). Written by the `player` module
/// (spawning, claiming, an unplugged controller); read by every input system.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct ControlledBy(pub PlayerDevice);

/// The character a player entity plays (from its `PartyMember`). Saves and the run-over screen
/// read it; `RunState::character` stays Player 1's.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct PlaysCharacter(pub CharacterId);

/// Whose window this is: put it next to `ModalWindow` on the root of a window opened for one
/// player (inventory, shop, dialogue, crafting, runes, the full map), taken from what opened it.
/// In co-op only that player's device drives and closes the window; a window without an owner
/// belongs to everyone (the UI then gives it to the player on the device used last).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct WindowOwner(pub Entity);

/// Does `player` have a window open? A window without [`WindowOwner`] counts for everyone.
/// `windows` are the open windows (`Query<Option<&WindowOwner>, With<ModalWindow>>`).
pub fn has_window_open<'a>(
    player: Entity,
    mut windows: impl Iterator<Item = Option<&'a WindowOwner>>,
) -> bool {
    windows.any(|owner| owner.is_none_or(|owner| owner.0 == player))
}

/// One player in the [`Party`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct PartyMember {
    pub character: CharacterId,
    pub device: PlayerDevice,
}

/// Who plays this run, in slot order (member 0 is Player 1). Filled by character select
/// (or by "Continue" from the save); read when the players are spawned. Empty means "nobody
/// chose": one player with `RunState::character` on any device (tests, `SKIP_MENU=1`).
#[derive(Resource, Debug, Clone, Default, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct Party {
    pub members: Vec<PartyMember>,
}

impl Party {
    /// A party of one on any device (single-player).
    pub fn solo(character: CharacterId) -> Self {
        Self {
            members: vec![PartyMember {
                character,
                device: PlayerDevice::Any,
            }],
        }
    }

    /// Two or more members: co-op.
    pub fn is_coop(&self) -> bool {
        self.members.len() >= 2
    }

    /// Whether `device` already drives a member (`Any` counts as every device).
    pub fn has_device(&self, device: PlayerDevice) -> bool {
        self.members.iter().any(|m| {
            m.device == device
                || (m.device == PlayerDevice::Any && device != PlayerDevice::Unclaimed)
        })
    }
}

/// Keeps [`GameMode`] in step with the [`Party`]: co-op from two members on. An empty party
/// (nobody chose yet) leaves the mode alone.
pub fn sync_game_mode(party: Res<Party>, mut mode: ResMut<GameMode>) {
    if party.members.is_empty() {
        return;
    }
    let wanted = if party.is_coop() {
        GameMode::Coop
    } else {
        GameMode::SinglePlayer
    };
    mode.set_if_neq(wanted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_drive_only_their_own_player() {
        let pad = Entity::from_raw_u32(5).unwrap();
        let other = Entity::from_raw_u32(6).unwrap();
        assert!(PlayerDevice::Any.uses_keyboard());
        assert!(PlayerDevice::Any.uses_pad(pad));
        assert!(PlayerDevice::KeyboardMouse.uses_keyboard());
        assert!(!PlayerDevice::KeyboardMouse.uses_pad(pad));
        assert!(PlayerDevice::Gamepad(pad).uses_pad(pad));
        assert!(!PlayerDevice::Gamepad(pad).uses_pad(other));
        assert!(!PlayerDevice::Gamepad(pad).uses_keyboard());
        assert!(!PlayerDevice::Unclaimed.uses_keyboard());
        assert!(!PlayerDevice::Unclaimed.uses_pad(pad));
    }

    #[test]
    fn the_mode_follows_the_party() {
        let mut app = App::new();
        app.init_resource::<GameMode>()
            .init_resource::<Party>()
            .add_systems(Update, sync_game_mode);
        app.update();
        assert_eq!(*app.world().resource::<GameMode>(), GameMode::SinglePlayer);
        let character = CharacterId("wanderer");
        let mut party = Party::solo(character);
        party.members.push(PartyMember {
            character,
            device: PlayerDevice::KeyboardMouse,
        });
        app.insert_resource(party);
        app.update();
        assert_eq!(*app.world().resource::<GameMode>(), GameMode::Coop);
        app.world_mut().resource_mut::<Party>().members.pop();
        app.update();
        assert_eq!(*app.world().resource::<GameMode>(), GameMode::SinglePlayer);
    }
}
