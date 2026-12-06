//! The player module's public face: its system sets, the reach rule for interacting with
//! things, the message sent when something can't be reached, and dodging (task 36).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// The movement systems (in `FixedUpdate`). Other modules can order against them, e.g. combat
/// checking attack range `.after(MovementSystems)` to see this tick's positions.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MovementSystems;

/// The input systems (in `Update`) that turn mouse and keyboard into intents. Systems that fake
/// input (demos, tests) or must see this frame's intents can order against it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlayerInputSystems;

pub use super::reach::{REACH_SLACK, can_get_to, within_reach};

/// What a click at the mouse cursor would pick (a `SystemParam`): the monster or thing nearest
/// the cursor within a generous radius, else the ground. The UI uses it to outline and name
/// what a click would pick.
pub use super::input::{ClickTarget, CursorPick};

/// Is the mouse over a button (a `SystemParam`)? Only buttons keep clicks from the world; the
/// HUD lets them through. The UI uses it so the hover outline agrees with what a click does.
pub use super::input::UiUnderPointer;

/// What a player has selected (by clicking it, with a controller's targeting, or by fighting
/// back): a monster, chest, NPC, station, loot or plant. On the *player* entity, so each player in co-op
/// has their own. The player module adds and removes it (from [`SelectIntent`]) and drops it when
/// the target dies, despawns or the floor changes; the UI draws a marker under `target`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct Selection {
    pub target: Entity,
}

/// Select `target` for `player`, or clear the selection (`None`). Written by input: mouse
/// clicks and Esc, and on a controller the next-target button, right-stick flicks and B.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectIntent {
    pub player: Entity,
    pub target: Option<Entity>,
}

/// The interact key (Space by default) for `player`:
/// - with a selected monster: walk up and attack it;
/// - with something else selected (chest, NPC, station, stairs...): walk there and interact;
/// - with nothing selected: interact with the nearest thing in reach (loot or a plant at your
///   feet, a chest next to you, an NPC); nothing near → nothing happens. It never walks across
///   the map without a selection.
///
/// `attack_nearest` (the controller's A button): with nothing selected and nothing in reach,
/// select the nearest monster close by or in front and attack it.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickInteractIntent {
    pub player: Entity,
    pub attack_nearest: bool,
}

/// The player clicked something interactable, but couldn't get to it: the walk ended and it is
/// still out of reach (behind a wall, on a ledge, across water). Sent by the player module; the
/// UI shows a toast.
#[derive(Message, Debug, Clone, Copy)]
pub struct InteractionOutOfReach {
    pub actor: Entity,
    pub target: Entity,
}

/// `player` leaves the game (local co-op, task 33). Only in the hub, and never the last player:
/// the character is removed, and with one player left the game is single-player again.
/// Sent by the pause menu.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaveRequested {
    pub player: Entity,
}

// ---------------------------------------------------------------------------------------------
// Dodging: a dash or a roll (task 36)
// ---------------------------------------------------------------------------------------------

pub use crate::core::races::{DodgeKind, DodgeMove};

/// Dodge (Shift, or B on a controller): `entity` dashes or rolls along `direction` (horizontal,
/// any length; zero means "the way it faces"). Input writes it for players; the player module
/// carries it out for any entity with a [`Dodger`], so a monster could dodge too.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct DodgeIntent {
    pub entity: Entity,
    pub direction: Vec3,
}

/// This entity can dodge, and how. Players get it from their race (`core::races::DodgeDef`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Dodger(pub DodgeMove);

/// Time until the next dodge (seconds); `total` is the whole wait, for the HUD's shade.
/// Added together with [`Dodger`].
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct DodgeCooldown {
    pub remaining: f32,
    pub total: f32,
}

impl DodgeCooldown {
    pub fn is_ready(&self) -> bool {
        self.remaining.is_nan() || self.remaining <= 0.0
    }

    /// How much of the wait is left: 1 just after dodging, 0 when ready.
    pub fn fraction(&self) -> f32 {
        if self.total > 0.0 && self.remaining.is_finite() {
            (self.remaining / self.total).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// On an entity in the middle of a dodge (gameplay state, in `FixedUpdate`). While it's there
/// the entity follows the dodge instead of its walk, can't attack or cast (combat checks), and
/// can't be hit during the immunity window ([`Dodging::is_immune`]). The animation module
/// shows it; the audio module pauses footsteps.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Dodging {
    pub dodge: DodgeMove,
    /// Horizontal, unit length.
    pub direction: Vec3,
    /// Seconds since it started.
    pub elapsed: f32,
}

impl Dodging {
    /// In the immunity window right now (the middle of the motion)?
    pub fn is_immune(&self) -> bool {
        self.dodge.is_immune_at(self.elapsed)
    }

    /// 0 at the start, 1 at the end.
    pub fn progress(&self) -> f32 {
        if self.dodge.duration_secs > 0.0 {
            (self.elapsed / self.dodge.duration_secs).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

/// A dodge started (for the animation, the whoosh and anything else that reacts to it).
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct DodgeStarted {
    pub entity: Entity,
    pub dodge: DodgeMove,
    /// Horizontal, unit length.
    pub direction: Vec3,
}

/// Why a dodge didn't happen (only the reasons worth telling the player).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DodgeRefusal {
    /// Over the carry limit (`inventory::api::Encumbered`): no dodging at all.
    Encumbered,
    /// Still waiting for the cooldown.
    CoolingDown,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DodgeRefused {
    pub entity: Entity,
    pub reason: DodgeRefusal,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<InteractionOutOfReach>()
        .add_message::<SelectIntent>()
        .add_message::<QuickInteractIntent>()
        .add_message::<LeaveRequested>()
        .add_message::<DodgeIntent>()
        .add_message::<DodgeStarted>()
        .add_message::<DodgeRefused>();
}
