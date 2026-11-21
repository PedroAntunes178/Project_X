//! Skills. Owned by: progression (task 5).

use bevy::prelude::*;

use crate::core::ids::SkillId;
use crate::core::registry::RegisterContent;
use crate::core::skills::{SkillCategory, SkillDef};

pub const FORAGING: SkillId = SkillId("foraging");
pub const POTION_MAKING: SkillId = SkillId("potion_making");
pub const COOKING: SkillId = SkillId("cooking");
pub const RUNE_READING: SkillId = SkillId("rune_reading");
pub const RUNE_INSCRIBING: SkillId = SkillId("rune_inscribing");
pub const SWORD: SkillId = SkillId("sword");
pub const STAFF: SkillId = SkillId("staff");
pub const LIGHT_ARMOR: SkillId = SkillId("light_armor");
pub const HEAVY_ARMOR: SkillId = SkillId("heavy_armor");

pub fn register(app: &mut App) {
    let skills = [
        (FORAGING, "Foraging", SkillCategory::Gathering),
        (POTION_MAKING, "Potion Making", SkillCategory::Crafting),
        (COOKING, "Cooking", SkillCategory::Crafting),
        (RUNE_READING, "Rune Reading", SkillCategory::Runes),
        (RUNE_INSCRIBING, "Rune Inscribing", SkillCategory::Runes),
        (SWORD, "Sword", SkillCategory::Proficiency),
        (STAFF, "Staff", SkillCategory::Proficiency),
        (LIGHT_ARMOR, "Light Armor", SkillCategory::Proficiency),
        (HEAVY_ARMOR, "Heavy Armor", SkillCategory::Proficiency),
    ];
    for (id, name, category) in skills {
        app.register_content(SkillDef { id, name, category });
    }
}
