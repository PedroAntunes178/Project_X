//! Races, body types, and how wearable items look on each body type.
//!
//! A **race** (`RaceDef`: human, avian, tiefling, orc...) decides what a character starts
//! with and how it grows: its **starting stats** and its **talent**, one or more stats that
//! gain XP a little faster (the multiplier itself is applied by `progression`, where stat XP
//! is granted). Races differ in shape, not in power: every race starts with the same stat total
//! and the same total talent bonus.
//!
//! A race also has a **body type** (`RaceDef::body`). Several races can share one body: every
//! playable character today is a KayKit `Rig_Medium` body of about the same size, so they all
//! share `content::races::MEDIUM` and one look per armor fits all of them.
//!
//! **Armor is universal in gameplay**: any race can wear any armor, unless an item has a
//! `Requirement::Race` (kept for a few special racial items). What differs per body type is the
//! *look*: each armor (or backpack) has one model per body type. Those models live in their own
//! registry (`AppearanceDef`) instead of on the item, so a DLC body can add looks for existing
//! armor without touching the armor's definition. If a race ever needs its own look again
//! (say, wings through a cloak), give it its own body type.
//!
//! An appearance model is a set of **overlay pieces** named after the rig parts (a chestplate
//! named `Body`, a pauldron `ArmLeft`, a helmet `Head`...). When the item is equipped, each
//! piece is attached to the matching part and animates with it. A placeholder appearance
//! (a single primitive) is attached to `Body`. See `docs/design/rigs.md`.
//!
//! If an item has no appearance for a body type yet, it still works; it just isn't shown.
//!
//! ## Dodging (task 36)
//! Every race can **dodge** (Shift): the avian dashes, the others roll. How is content data,
//! a [`DodgeDef`] per race (the numbers are a [`DodgeMove`]); a race without one rolls like a
//! human ([`DodgeMove::DEFAULT`]). `DodgeMove` names no race, so a monster could dodge later
//! with the same numbers and the same movement code (`player::api::Dodger`).

use super::ids::{BodyId, CharacterId, ItemId, ModelId, RaceId};
use super::monsters::CharacterDef;
use super::registry::{Definition, Registry};
use super::rigs::RigTemplate;
use super::stats::Stat;
use bevy::prelude::Reflect;

#[derive(Debug, Clone)]
pub struct RaceDef {
    pub id: RaceId,
    pub name: &'static str,
    /// The rig every model of this race follows (part names armor attaches to). Humanoid
    /// races are `RigTemplate::Skinned`: armor pieces named after parts follow the bones
    /// (`core::rigs::part_bone`).
    pub rig: RigTemplate,
    /// The body type: which look of an armor or backpack this race wears (`AppearanceDef`).
    pub body: BodyId,
    /// Starting stat values, indexed by `Stat::index()`.
    pub starting_stats: [u32; 5],
    /// The inherent talent: stats that gain XP faster, with their XP multiplier
    /// (`(Stat::Agility, 1.15)` = 15% more Agility XP). Stats not listed gain XP normally.
    /// `progression::api::talent_multiplier` applies it.
    pub talent: &'static [(Stat, f32)],
    // How the race dodges is its `DodgeDef` (below), a registry of its own like the looks.
}

impl Definition for RaceDef {
    type Id = RaceId;
    fn id(&self) -> RaceId {
        self.id
    }
}

impl RaceDef {
    /// Content validation: talents are modest positive multipliers, each stat at most once.
    pub fn validate(&self) -> Result<(), String> {
        for (i, (stat, multiplier)) in self.talent.iter().enumerate() {
            if !multiplier.is_finite() || *multiplier < 1.0 || *multiplier > 2.0 {
                return Err(format!(
                    "talent for {} must be between 1 and 2: {multiplier}",
                    stat.name()
                ));
            }
            if self.talent[..i].iter().any(|(s, _)| s == stat) {
                return Err(format!("talent lists {} twice", stat.name()));
            }
        }
        Ok(())
    }
}

/// The stats `character` starts a run with: its race's starting stats. `None` if the
/// character or its race isn't registered.
pub fn starting_stats(
    characters: &Registry<CharacterDef>,
    races: &Registry<RaceDef>,
    character: CharacterId,
) -> Option<[u32; 5]> {
    let race = characters.get(character)?.race;
    races.get(race).map(|r| r.starting_stats)
}

/// What a dodge looks like: the same gameplay (a quick move with a moment of immunity), shown
/// differently by the animation module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub enum DodgeKind {
    /// A quick, low glide (the avian).
    Dash,
    /// A roll: the body tucks and turns over once.
    Roll,
}

/// The numbers of a dodge. Distances in meters, times in seconds.
///
/// The character moves `distance` along the floor in `duration_secs` (it stops early at an
/// obstacle, and the dodge still lasts its whole duration), and can't be hit for
/// `immune_secs` in the *middle* of it: dodging too early or too late doesn't help, so timing
/// matters. The next dodge is possible `cooldown_secs` after this one started.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct DodgeMove {
    pub kind: DodgeKind,
    pub distance: f32,
    pub duration_secs: f32,
    pub cooldown_secs: f32,
    pub immune_secs: f32,
}

impl DodgeMove {
    /// The roll of a race without a [`DodgeDef`] (the human's numbers).
    pub const DEFAULT: Self = Self {
        kind: DodgeKind::Roll,
        distance: 3.0,
        duration_secs: 0.45,
        cooldown_secs: super::difficulty::DODGE_COOLDOWN_SECS,
        immune_secs: super::difficulty::DODGE_IMMUNE_SECS,
    };

    /// Ground speed (m/s) while dodging.
    pub fn speed(&self) -> f32 {
        if self.duration_secs > 0.0 {
            self.distance / self.duration_secs
        } else {
            0.0
        }
    }

    /// When (seconds since the dodge started) the immunity begins and ends: `immune_secs`
    /// centred on the middle of the motion.
    pub fn immune_window(&self) -> (f32, f32) {
        let immune = self.immune_secs.clamp(0.0, self.duration_secs.max(0.0));
        let start = (self.duration_secs - immune) / 2.0;
        (start, start + immune)
    }

    /// Can't be hit `elapsed` seconds into the dodge?
    pub fn is_immune_at(&self, elapsed: f32) -> bool {
        let (start, end) = self.immune_window();
        elapsed >= start && elapsed < end
    }

    /// Content validation: positive, finite numbers; the immunity fits in the motion.
    pub fn validate(&self) -> Result<(), String> {
        let numbers = [
            ("distance", self.distance),
            ("duration_secs", self.duration_secs),
            ("cooldown_secs", self.cooldown_secs),
            ("immune_secs", self.immune_secs),
        ];
        for (name, value) in numbers {
            if !value.is_finite() || value <= 0.0 || value > 20.0 {
                return Err(format!("dodge {name} must be between 0 and 20: {value}"));
            }
        }
        if self.immune_secs > self.duration_secs {
            return Err("a dodge can't be immune for longer than it lasts".into());
        }
        Ok(())
    }
}

impl Default for DodgeMove {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How one race dodges.
#[derive(Debug, Clone)]
pub struct DodgeDef {
    pub race: RaceId,
    pub dodge: DodgeMove,
}

impl Definition for DodgeDef {
    type Id = RaceId;
    fn id(&self) -> RaceId {
        self.race
    }
}

/// How `race` dodges: its [`DodgeDef`], or [`DodgeMove::DEFAULT`] if it has none (or the
/// registry is missing, as in small test apps).
pub fn dodge_of(dodges: Option<&Registry<DodgeDef>>, race: RaceId) -> DodgeMove {
    dodges
        .and_then(|d| d.get(race))
        .map_or(DodgeMove::DEFAULT, |d| d.dodge)
}

/// How a wearable item (armor, backpack) looks on one body type.
#[derive(Debug, Clone)]
pub struct AppearanceDef {
    pub item: ItemId,
    pub body: BodyId,
    /// Overlay pieces named after the body's rig parts (see the module docs).
    pub model: ModelId,
}

impl Definition for AppearanceDef {
    type Id = (ItemId, BodyId);
    fn id(&self) -> (ItemId, BodyId) {
        (self.item, self.body)
    }
}

/// The model to show for `item` worn by a character of `race`, if one exists: the look for
/// the race's body type.
pub fn appearance_of(
    appearances: &Registry<AppearanceDef>,
    races: &Registry<RaceDef>,
    item: ItemId,
    race: RaceId,
) -> Option<ModelId> {
    let body = races.get(race)?.body;
    appearances.get((item, body)).map(|a| a.model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn race(id: &'static str, body: &'static str) -> RaceDef {
        RaceDef {
            id: RaceId(id),
            name: id,
            rig: RigTemplate::Skinned,
            body: BodyId(body),
            starting_stats: [10; 5],
            talent: &[],
        }
    }

    #[test]
    fn appearances_are_looked_up_by_body_type() {
        let mut races = Registry::default();
        races.register(race("human", "medium"));
        races.register(race("orc", "medium"));
        races.register(race("giant", "large"));
        let mut appearances = Registry::default();
        appearances.register(AppearanceDef {
            item: ItemId("iron_mail"),
            body: BodyId("medium"),
            model: ModelId("iron_mail_medium"),
        });
        let look = |race| appearance_of(&appearances, &races, ItemId("iron_mail"), RaceId(race));
        // Two races sharing a body share the look.
        assert_eq!(look("human"), Some(ModelId("iron_mail_medium")));
        assert_eq!(look("orc"), Some(ModelId("iron_mail_medium")));
        // Another body has no look yet; an unknown race has none either.
        assert_eq!(look("giant"), None);
        assert_eq!(look("ratfolk"), None);
    }

    #[test]
    fn the_immunity_is_in_the_middle_of_the_dodge() {
        let roll = DodgeMove {
            duration_secs: 0.6,
            immune_secs: 0.2,
            ..DodgeMove::DEFAULT
        };
        let (start, end) = roll.immune_window();
        assert!((start - 0.2).abs() < 1e-6 && (end - 0.4).abs() < 1e-6);
        assert!(!roll.is_immune_at(0.0));
        assert!(!roll.is_immune_at(0.19));
        assert!(roll.is_immune_at(0.21));
        assert!(roll.is_immune_at(0.39));
        assert!(!roll.is_immune_at(0.41));
        assert!(!roll.is_immune_at(f32::NAN));
        assert!((roll.speed() - 5.0).abs() < 1e-5);
        assert_eq!(DodgeMove::DEFAULT.validate(), Ok(()));
        let too_long = DodgeMove {
            immune_secs: 1.0,
            ..roll
        };
        assert!(too_long.validate().is_err());
        let broken = DodgeMove {
            distance: f32::NAN,
            ..roll
        };
        assert!(broken.validate().is_err());
    }

    #[test]
    fn races_without_a_dodge_roll_like_a_human() {
        let mut dodges = Registry::default();
        let dash = DodgeMove {
            kind: DodgeKind::Dash,
            ..DodgeMove::DEFAULT
        };
        dodges.register(DodgeDef {
            race: RaceId("avian"),
            dodge: dash,
        });
        assert_eq!(dodge_of(Some(&dodges), RaceId("avian")), dash);
        assert_eq!(dodge_of(Some(&dodges), RaceId("orc")), DodgeMove::DEFAULT);
        assert_eq!(dodge_of(None, RaceId("avian")), DodgeMove::DEFAULT);
    }

    #[test]
    fn talents_are_validated() {
        let mut r = race("avian", "medium");
        r.talent = &[(Stat::Agility, 1.15), (Stat::Dexterity, 1.15)];
        assert!(r.validate().is_ok());
        r.talent = &[(Stat::Agility, 0.9)];
        assert!(r.validate().is_err());
        r.talent = &[(Stat::Agility, 1.1), (Stat::Agility, 1.1)];
        assert!(r.validate().is_err());
    }
}
