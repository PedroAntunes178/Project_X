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

use super::ids::{BodyId, CharacterId, ItemId, ModelId, RaceId};
use super::monsters::CharacterDef;
use super::registry::{Definition, Registry};
use super::rigs::RigTemplate;
use super::stats::Stat;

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
    // Task 36 adds how this race dodges (avian dash, orc heavy roll, human/tiefling roll).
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
