//! Races (body types) and how wearable items look on each of them.
//!
//! **Armor is universal in gameplay**: any race can wear any armor, unless an item has a
//! `Requirement::Race` (kept for a few special racial items). What differs per race is the
//! *look*: races have different body shapes, so each armor (or backpack) has one model per race.
//! Those models live in their own registry (`AppearanceDef`) instead of on the item, so a DLC
//! race can add looks for existing armor without touching the armor's definition.
//!
//! An appearance model is a set of **overlay pieces** named after the race's rig parts (a
//! chestplate named `Body`, a pauldron `ArmLeft`, a helmet `Head`...). When the item is equipped,
//! each piece is attached to the matching part and animates with it. A placeholder appearance
//! (a single primitive) is attached to `Body`. See `docs/design/rigs.md`.
//!
//! If an item has no appearance for a race yet, it still works; it just isn't shown.

use super::ids::{ItemId, ModelId, RaceId};
use super::registry::{Definition, Registry};
use super::rigs::RigTemplate;

#[derive(Debug, Clone)]
pub struct RaceDef {
    pub id: RaceId,
    pub name: &'static str,
    /// The rig every model of this race follows (part names armor attaches to). Humanoid
    /// races are `RigTemplate::Skinned`: armor pieces named after parts follow the bones
    /// (`core::rigs::part_bone`).
    pub rig: RigTemplate,
}

impl Definition for RaceDef {
    type Id = RaceId;
    fn id(&self) -> RaceId {
        self.id
    }
}

/// How a wearable item (armor, backpack) looks on one race.
#[derive(Debug, Clone)]
pub struct AppearanceDef {
    pub item: ItemId,
    pub race: RaceId,
    /// Overlay pieces named after the race's rig parts (see the module docs).
    pub model: ModelId,
}

impl Definition for AppearanceDef {
    type Id = (ItemId, RaceId);
    fn id(&self) -> (ItemId, RaceId) {
        (self.item, self.race)
    }
}

/// The model to show for `item` worn by `race`, if one exists.
pub fn appearance_of(
    appearances: &Registry<AppearanceDef>,
    item: ItemId,
    race: RaceId,
) -> Option<ModelId> {
    appearances.get((item, race)).map(|a| a.model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearances_are_looked_up_per_race() {
        let mut appearances = Registry::default();
        appearances.register(AppearanceDef {
            item: ItemId("iron_mail"),
            race: RaceId("human"),
            model: ModelId("iron_mail_human"),
        });
        let found = appearance_of(&appearances, ItemId("iron_mail"), RaceId("human"));
        assert_eq!(found, Some(ModelId("iron_mail_human")));
        assert_eq!(
            appearance_of(&appearances, ItemId("iron_mail"), RaceId("ratfolk")),
            None
        );
    }
}
