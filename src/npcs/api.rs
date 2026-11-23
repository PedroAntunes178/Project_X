//! The NPCs module's public face: the `Npc` component, the dialogue choice intent, the facts
//! this module announces, its system set and its pure formulas (healer prices, tavern hints).
//!
//! | Message                  | Kind    | Meaning                                              |
//! |--------------------------|---------|------------------------------------------------------|
//! | [`DialogueChoiceIntent`] | intent  | a player picked an option in the dialogue box        |
//! | [`DialogueStarted`]      | fact    | a player started talking to an NPC (audio: greeting) |
//! | [`DialogueEnded`]        | fact    | the conversation is over (window closed)             |
//! | [`Healed`]               | fact    | the healer healed a player for gold                  |
//! | [`KitReceived`]          | fact    | the greeter handed out a weapon / the Tower Key      |
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::abilities::AbilityKind;
use crate::core::equipment::EquipSlot;
use crate::core::ids::ItemId;

pub use super::rules::{HEAL_GOLD_PER_HP, HealQuote, boss_hint, heal_fee, heal_quote, rough_floor};

/// The NPCs module's systems. They all run in `Update` during a run (dialogue is bookkeeping:
/// it keeps working while the dialogue box freezes single-player).
///
/// A module that reacts to the requests NPCs send can order itself `.after(NpcsSystems)`, e.g.
/// the shop opening on `OpenShopRequested` after the dialogue window has been closed.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct NpcsSystems;

// ------------------------------------------------------------------------------ components

/// A talking NPC. The name is one of `core::grid::npc` (`npc::GREETER`, `npc::HEALER`...),
/// the same name world generation used in `SpawnKind::Npc`.
///
/// NPC entities also carry `Name` (shown in the dialogue box), `Faction::Neutral` (nobody can
/// hurt them), `Interactable`, `Model`, `Health` (so the animation module breathes life into
/// them) and `FloorPos`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Npc(pub &'static str);

// ------------------------------------------------------------------------------ intents

/// What a dialogue option does when picked. Built only from `core` types, so any module (or,
/// later, the network layer) can send a [`DialogueChoiceIntent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogueAction {
    /// Just move to the next line.
    None,
    /// Greeter: the preset kit with this weapon (weapon, starter items, Tower Key).
    TakeKit(ItemId),
    /// Greeter: start the tutorial with this weapon (weapon, a rune, herbs to gather).
    StartTutorial(ItemId),
    /// Greeter: every lesson done; the Tower Key, starter items and a small bonus.
    FinishTutorial,
    /// Greeter: stop the tutorial early; the Tower Key and starter items.
    SkipTutorial,
    /// Healer: heal as much as the player can afford (all missing health if possible).
    Heal,
    /// Merchant / tavern keeper: open their shop (`merchants::api::OpenShopRequested`).
    Trade(&'static str),
    /// Rune teacher: read this carried rune safely, for a fee.
    SafeRead(ItemId),
    /// Rune teacher: lift the curse from this slot of the equipped weapon or armor.
    RemoveCurse {
        item: EquipSlot,
        kind: AbilityKind,
        index: usize,
    },
}

/// Where the conversation goes after an option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Show this node of the NPC's dialogue tree.
    Node(&'static str),
    /// The conversation is over: the dialogue box closes.
    End,
}

/// One option of the dialogue box: what it does, then where it leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogueOption {
    pub action: DialogueAction,
    pub next: Next,
}

/// `player` picked `option` in their open conversation. The NPCs module checks that the option
/// is really on offer right now (a stale button does nothing), performs the action and moves
/// the conversation on.
#[derive(Message, Debug, Clone, Copy)]
pub struct DialogueChoiceIntent {
    pub player: Entity,
    pub option: DialogueOption,
}

// ------------------------------------------------------------------------------ facts

/// `player` started talking to `npc` (the dialogue box opens).
#[derive(Message, Debug, Clone, Copy)]
pub struct DialogueStarted {
    pub player: Entity,
    pub npc: Entity,
}

/// `player`'s conversation with `npc` is over (picked "Goodbye", Esc, walked away...).
#[derive(Message, Debug, Clone, Copy)]
pub struct DialogueEnded {
    pub player: Entity,
    pub npc: Entity,
}

/// The healer raised `patient`'s health by `amount` for `fee` gold (already applied).
#[derive(Message, Debug, Clone, Copy)]
pub struct Healed {
    pub patient: Entity,
    pub amount: f32,
    pub fee: u32,
}

/// The greeter gave `player` something that shapes the run. The items themselves arrive
/// through `ItemGained`/`GoldGained` like any other items.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitReceived {
    /// The run's weapon (also stored in `RunState::weapon`). `tutorial` when it came with the
    /// tutorial instead of the preset kit.
    Weapon {
        player: Entity,
        weapon: ItemId,
        tutorial: bool,
    },
    /// The Tower Key and starter items: the stairs down are open to this player.
    TowerKey { player: Entity },
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<DialogueChoiceIntent>()
        .add_message::<DialogueStarted>()
        .add_message::<DialogueEnded>()
        .add_message::<Healed>()
        .add_message::<KitReceived>();
}
