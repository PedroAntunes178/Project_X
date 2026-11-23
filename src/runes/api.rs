//! The runes module's public face: what other modules (UI, NPCs, merchants, audio) send to it
//! and hear back from it.
//!
//! | Message in               | Sent by                         | What happens                  |
//! |--------------------------|---------------------------------|-------------------------------|
//! | [`ReadRuneIntent`]       | inventory window, rune desk     | read a rune (mishap chance)   |
//! | [`SafeReadRequested`]    | rune teacher NPC (task 13)      | read a rune safely, for a fee |
//! | [`InscribeIntent`]       | rune desk window                | inscribe a known ability      |
//! | [`BlindInscribeIntent`]  | rune desk window                | gamble with an unread rune    |
//! | [`RemoveCurseRequested`] | rune teacher NPC (task 13)      | lift a curse, for a fee       |
//! | [`AbilityLearned`]       | anyone (runes, NPCs, scrolls)   | added to `known_abilities`    |
//!
//! Facts out: [`AbilityLearned`], [`RuneRead`], [`Inscribed`], [`CurseRemoved`] and
//! [`RunesRefused`] (with a [`RunesRefusal`] the UI can turn into a message).
//!
//! All of these are *bookkeeping*: they take no gameplay time, so the runes module handles them
//! in `Update` (in [`RunesSystems`]), and they work while a window freezes single-player. Harm
//! they cause (backfire damage, a mishap status) goes through `DamageRequested`/`ApplyStatus`,
//! which land on the next gameplay tick (after the window closes, in single-player).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::abilities::{AbilityKind, Inscription};
use crate::core::equipment::EquipSlot;
use crate::core::ids::{AbilityId, ItemId};

pub use super::rules::{
    BLIND_INSCRIBE_XP, CURSE_REMOVAL_BASE_FEE, INSCRIBE_XP, READ_XP, SAFE_READING_BASE_FEE,
    blind_chances, curse_removal_fee, fits_slot, ink_cost, inscription_at, matching_slots,
    safe_reading_fee,
};

/// The runes module's systems: bookkeeping (reading, inscribing, the rune desk window) in
/// `Update`, ability behaviours and curses in `FixedUpdate`. Order against it, e.g. an NPC
/// window `.before(RunesSystems)` so its requests are handled in the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunesSystems;

// ------------------------------------------------------------------------------------ slots

/// One rune slot of the equipped weapon or armor.
///
/// `item` is `EquipSlot::Weapon` or `EquipSlot::Armor` (backpacks have no rune slots), `kind`
/// picks the active or passive list of `ItemInstance` inscriptions, and `index` the slot in it.
/// Active slot 0/1 of the weapon are Q/W, of the armor E/D.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuneSlot {
    pub item: EquipSlot,
    pub kind: AbilityKind,
    pub index: usize,
}

impl RuneSlot {
    pub const fn new(item: EquipSlot, kind: AbilityKind, index: usize) -> Self {
        Self { item, kind, index }
    }

    /// A short label: "Weapon Q", "Armor D", "Armor passive 2".
    pub fn label(&self) -> String {
        let item = match self.item {
            EquipSlot::Weapon => "Weapon",
            EquipSlot::Armor => "Armor",
            EquipSlot::Backpack => "Backpack",
        };
        match (self.kind, self.item, self.index) {
            (AbilityKind::Active, EquipSlot::Weapon, 0) => format!("{item} Q"),
            (AbilityKind::Active, EquipSlot::Weapon, 1) => format!("{item} W"),
            (AbilityKind::Active, EquipSlot::Armor, 0) => format!("{item} E"),
            (AbilityKind::Active, EquipSlot::Armor, 1) => format!("{item} D"),
            (AbilityKind::Active, _, i) => format!("{item} active {}", i + 1),
            (AbilityKind::Passive, _, i) => format!("{item} passive {}", i + 1),
        }
    }
}

// --------------------------------------------------------------------------- requests in

/// `entity` learned an ability this run (read a rune, rune teacher, NPC...).
/// The `runes` module adds it to `RunState::known_abilities`.
#[derive(Message, Debug, Clone, Copy)]
pub struct AbilityLearned {
    pub entity: Entity,
    pub ability: AbilityId,
}

/// Read a carried rune. Above your Rune Reading level it may go wrong (see [`RuneRead`]).
/// Refused while a hostile is near (you need a moment of calm), or if the ability is known.
#[derive(Message, Debug, Clone, Copy)]
pub struct ReadRuneIntent {
    pub reader: Entity,
    pub rune: ItemId,
}

/// The rune teacher reads `rune` for `reader`: no mishap, no hostile check. `fee` gold is taken
/// from the reader's `Gold` only if the reading happens (see [`safe_reading_fee`] for the usual
/// price); otherwise [`RunesRefused`] says why and nothing is charged.
#[derive(Message, Debug, Clone, Copy)]
pub struct SafeReadRequested {
    pub reader: Entity,
    pub rune: ItemId,
    pub fee: u32,
}

/// Inscribe a *known* ability into `slot` at the rune desk/stone `station`, paying Rune Ink.
/// A slot that already holds an ability is only overwritten with `overwrite: true` (the window
/// asks first). Cursed slots can't be written until the curse is removed.
#[derive(Message, Debug, Clone, Copy)]
pub struct InscribeIntent {
    pub inscriber: Entity,
    pub station: Entity,
    pub ability: AbilityId,
    pub slot: RuneSlot,
    pub overwrite: bool,
}

/// Blind-inscribe an *unread* rune into `slot` at `station`: costs ink, uses up the rune, and
/// may succeed, shatter, backfire or curse the slot (see [`BlindOutcome`]).
#[derive(Message, Debug, Clone, Copy)]
pub struct BlindInscribeIntent {
    pub inscriber: Entity,
    pub station: Entity,
    pub rune: ItemId,
    pub slot: RuneSlot,
    pub overwrite: bool,
}

/// The rune teacher lifts the curse in `slot` of `entity`'s equipped weapon/armor. `fee` gold
/// is taken only if there is a curse to remove (see [`curse_removal_fee`]).
#[derive(Message, Debug, Clone, Copy)]
pub struct RemoveCurseRequested {
    pub entity: Entity,
    pub slot: RuneSlot,
    pub fee: u32,
}

// ------------------------------------------------------------------------------ facts out

/// What went wrong while reading a rune above your level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMishap {
    /// The rune's magic hits the reader (damage).
    Backfire,
    /// A negative status (burning, poison, frozen) from `content::abilities::MISHAP_STATUSES`.
    Status,
    /// The rune breaks and is lost.
    Shattered,
}

/// `reader` read `rune`. `mishap: None` = success: the ability was learned (an
/// [`AbilityLearned`] is sent too) and the rune is kept.
#[derive(Message, Debug, Clone, Copy)]
pub struct RuneRead {
    pub reader: Entity,
    pub rune: ItemId,
    pub ability: AbilityId,
    pub mishap: Option<ReadMishap>,
    /// Read by the rune teacher (no risk).
    pub safe: bool,
}

/// How a blind inscription turned out. The rune is used up in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlindOutcome {
    /// Inscribed, and the ability is now known.
    Success,
    /// The rune breaks; the slot is unchanged.
    Shattered,
    /// Damage or a negative status on the inscriber; the slot is unchanged.
    Backfire,
    /// A curse now fills the slot.
    Cursed(AbilityId),
}

/// An inscription attempt finished (ink was spent). `result` is what the slot holds now when it
/// changed, or `None` when it didn't (a failed known inscription, a shattered or backfired blind
/// one). `blind` is set for blind inscriptions.
#[derive(Message, Debug, Clone, Copy)]
pub struct Inscribed {
    pub inscriber: Entity,
    pub slot: RuneSlot,
    pub ability: AbilityId,
    pub result: Option<Inscription>,
    pub ink_spent: u32,
    pub blind: Option<BlindOutcome>,
}

/// The rune teacher removed `curse` from `slot` of `entity`'s gear (the slot is empty again).
#[derive(Message, Debug, Clone, Copy)]
pub struct CurseRemoved {
    pub entity: Entity,
    pub slot: RuneSlot,
    pub curse: AbilityId,
}

/// Why a runes request was refused (nothing happened and nothing was paid).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunesRefusal {
    /// The item isn't in the actor's bag.
    NotCarried,
    /// Not a rune (or unknown item / ability id).
    NotARune,
    /// Reading: the ability is already known. No need to read it again.
    AlreadyKnown,
    /// Blind inscribing: the rune is already read, inscribe it normally instead.
    NotUnread,
    /// Inscribing: the ability isn't known yet (read its rune first).
    NotKnown,
    /// A hostile is within `STATION_HOSTILE_RADIUS`.
    HostileNearby,
    /// Not close enough to the rune desk (or it isn't one).
    TooFar,
    /// Nothing equipped there, or the item has no such slot.
    NoSuchSlot,
    /// The ability doesn't fit that item or slot kind (e.g. a staff spell on a sword).
    DoesNotFit,
    /// The slot holds an ability and `overwrite` wasn't confirmed.
    SlotTaken,
    /// The slot is cursed: only the rune teacher can clear it.
    SlotCursed,
    /// Not enough Rune Ink.
    NotEnoughInk { needed: u32, carried: u32 },
    /// Not enough gold for the rune teacher's fee.
    NotEnoughGold { needed: u32 },
    /// Curse removal: the slot isn't cursed.
    NotCursed,
}

impl RunesRefusal {
    /// A short sentence for the player.
    pub fn text(&self) -> String {
        match self {
            RunesRefusal::NotCarried => "You don't have that rune.".into(),
            RunesRefusal::NotARune => "That isn't a rune.".into(),
            RunesRefusal::AlreadyKnown => "You already know that ability.".into(),
            RunesRefusal::NotUnread => "You know this rune: inscribe its ability instead.".into(),
            RunesRefusal::NotKnown => "You don't know that ability yet.".into(),
            RunesRefusal::HostileNearby => "You can't do that with enemies near.".into(),
            RunesRefusal::TooFar => "You need to stand at a rune desk.".into(),
            RunesRefusal::NoSuchSlot => "There is no such rune slot.".into(),
            RunesRefusal::DoesNotFit => "That ability doesn't fit this slot.".into(),
            RunesRefusal::SlotTaken => "That slot is already inscribed.".into(),
            RunesRefusal::SlotCursed => "That slot is cursed. The rune teacher can lift it.".into(),
            RunesRefusal::NotEnoughInk { needed, carried } => {
                format!("You need {needed} Rune Ink (you have {carried}).")
            }
            RunesRefusal::NotEnoughGold { needed } => format!("That costs {needed} gold."),
            RunesRefusal::NotCursed => "That slot isn't cursed.".into(),
        }
    }
}

/// A runes request by `actor` was refused.
#[derive(Message, Debug, Clone, Copy)]
pub struct RunesRefused {
    pub actor: Entity,
    pub reason: RunesRefusal,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<AbilityLearned>()
        .add_message::<ReadRuneIntent>()
        .add_message::<SafeReadRequested>()
        .add_message::<InscribeIntent>()
        .add_message::<BlindInscribeIntent>()
        .add_message::<RemoveCurseRequested>()
        .add_message::<RuneRead>()
        .add_message::<Inscribed>()
        .add_message::<CurseRemoved>()
        .add_message::<RunesRefused>();
}
