//! Pure helpers that turn game data into the words and colors the player sees.
//!
//! No ECS access here: every function takes plain data and returns a `String` or a `Color`,
//! so they are easy to unit test and other screens can reuse them through `ui::api`.

use bevy::prelude::*;

use crate::core::abilities::{AbilityDef, AbilityFits};
use crate::core::equipment::EquipSlot;
use crate::core::items::{
    BottleShape, ItemDef, ItemKind, UNIDENTIFIED_POTION_COLOR, UNIDENTIFIED_POTION_NAME,
    UNREAD_RUNE_NAME,
};
use crate::core::registry::Registry;
use crate::core::skills::SkillDef;
use crate::core::states::RunState;
use crate::core::stats::Requirement;
use crate::core::status::ActiveStatus;
use crate::core::tower::FloorKind;
use crate::effects::api::{ReturnBlocked, UseRefusal};

/// The name the player sees for an item *right now*.
///
/// - Potions are "Unknown Potion" until identified this run.
/// - Runes are "Unread Rune" until the player knows the ability they teach.
/// - Everything else uses its definition's name.
///
/// `run` is `None` outside a run (then nothing counts as identified).
pub fn item_display_name(def: &ItemDef, run: Option<&RunState>) -> String {
    match &def.kind {
        ItemKind::Potion(_) if !potion_identified(def, run) => UNIDENTIFIED_POTION_NAME.into(),
        ItemKind::Rune(rune) if !run.is_some_and(|r| r.known_abilities.contains(&rune.ability)) => {
            UNREAD_RUNE_NAME.into()
        }
        _ => def.name.into(),
    }
}

/// The liquid color of a potion (grey until identified), or `None` for other items.
pub fn item_display_color(def: &ItemDef, run: Option<&RunState>) -> Option<Color> {
    match &def.kind {
        ItemKind::Potion(info) if potion_identified(def, run) => Some(info.color),
        ItemKind::Potion(_) => Some(UNIDENTIFIED_POTION_COLOR),
        _ => None,
    }
}

fn potion_identified(def: &ItemDef, run: Option<&RunState>) -> bool {
    run.is_some_and(|r| r.potions.is_identified(def.id))
}

/// "Round bottle", "Tall bottle"...: lets players tell unknown potions apart.
pub fn bottle_name(shape: BottleShape) -> &'static str {
    match shape {
        BottleShape::Round => "Round bottle",
        BottleShape::Tall => "Tall bottle",
        BottleShape::Square => "Square bottle",
        BottleShape::Flask => "Flask",
        BottleShape::Teardrop => "Teardrop bottle",
        BottleShape::Squat => "Squat bottle",
    }
}

/// What a rune's ability fits, e.g. "Staff weapons", "Armor", "Any gear".
pub(super) fn fits_text(fits: AbilityFits, skills: &Registry<SkillDef>) -> String {
    match fits {
        AbilityFits::Weapon(skill) => format!("{} weapons", skill_name(skill, skills)),
        AbilityFits::Armor => "Armor".into(),
        AbilityFits::Any => "Any gear".into(),
    }
}

/// Details line for a rune: "Tier 2 | fits Staff weapons". Shown even when unread, so the
/// player can judge the risk of reading or blind-inscribing it.
pub(super) fn rune_details(def: &AbilityDef, skills: &Registry<SkillDef>) -> String {
    format!("Tier {} | fits {}", def.tier, fits_text(def.fits, skills))
}

/// A skill's display name, falling back to its ID.
pub(super) fn skill_name(skill: crate::core::ids::SkillId, skills: &Registry<SkillDef>) -> String {
    skills
        .get(skill)
        .map_or_else(|| skill.0.to_string(), |s| s.name.to_string())
}

/// "Strength 40", "Sword 5", "Elf only".
pub(super) fn requirement_text(requirement: &Requirement, skills: &Registry<SkillDef>) -> String {
    match *requirement {
        Requirement::Stat(stat, min) => format!("{} {min}", stat.name()),
        Requirement::Skill(skill, min) => format!("{} {min}", skill_name(skill, skills)),
        Requirement::Race(race) => format!("{} only", capitalize(race.0)),
    }
}

/// A status as shown on the HUD: "Poisoned Blade x5" for hit-based statuses, otherwise the
/// name and time left ("Burning 4s", "Well Fed 5m").
pub fn status_label(name: &str, status: &ActiveStatus) -> String {
    match status.charges {
        Some(charges) => format!("{name} x{charges}"),
        None => {
            let secs = status.remaining_secs.max(0.0).ceil() as u32;
            if secs >= 60 {
                format!("{name} {}m", secs.div_ceil(60))
            } else {
                format!("{name} {secs}s")
            }
        }
    }
}

/// Run time as "m:ss", or "h:mm:ss" past an hour.
pub fn format_time(secs: f32) -> String {
    let total = if secs.is_finite() {
        secs.max(0.0) as u64
    } else {
        0
    };
    let (hours, minutes, seconds) = (total / 3600, (total / 60) % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// "Floor 3 - Verdant Ruins", "Floor 0 - Hub", "Floor 5 - City", "Floor 10 - Boss".
pub(super) fn floor_label(depth: u32, kind: Option<FloorKind>, biome: Option<&str>) -> String {
    let place = match (kind, biome) {
        (Some(FloorKind::Hub), _) => "Hub".to_string(),
        (Some(FloorKind::City), Some(biome)) => format!("City - {biome}"),
        (Some(FloorKind::City), None) => "City".to_string(),
        (Some(FloorKind::Boss), _) => "Boss".to_string(),
        (_, Some(biome)) => biome.to_string(),
        (_, None) => String::new(),
    };
    if place.is_empty() {
        format!("Floor {depth}")
    } else {
        format!("Floor {depth} - {place}")
    }
}

/// The short message shown when an item can't be used.
pub fn refusal_text(reason: UseRefusal) -> &'static str {
    match reason {
        UseRefusal::NotCarried => "You don't have that",
        UseRefusal::UnknownItem => "Nothing happens",
        UseRefusal::WrongKind => "You can't use that this way",
        UseRefusal::NoCoating => "That can't coat a weapon",
        UseRefusal::Immobilized => "You can't move!",
        UseRefusal::Busy => "You're busy",
        UseRefusal::CantReturn(ReturnBlocked::BossFloor) => "The feather won't fly on a boss floor",
        UseRefusal::CantReturn(ReturnBlocked::NoCity) => "No city to return to yet",
        UseRefusal::CantReturn(ReturnBlocked::AlreadyThere) => "You're already in that city",
        UseRefusal::NothingToRecall => "Your past life has nothing more to teach you",
    }
}

/// "Weapon", "Armor", "Backpack".
pub(super) fn slot_name(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "Weapon",
        EquipSlot::Armor => "Armor",
        EquipSlot::Backpack => "Backpack",
    }
}

/// A short readable key name: `KeyQ` → "Q", `Digit1` → "1", `Escape` → "Esc".
pub fn key_name(key: KeyCode) -> String {
    let debug = format!("{key:?}");
    match key {
        KeyCode::Escape => "Esc".into(),
        KeyCode::Space => "Space".into(),
        KeyCode::ShiftLeft => "Shift".into(),
        KeyCode::ShiftRight => "Right Shift".into(),
        KeyCode::ArrowUp => "Up".into(),
        KeyCode::ArrowDown => "Down".into(),
        KeyCode::ArrowLeft => "Left".into(),
        KeyCode::ArrowRight => "Right".into(),
        _ => debug
            .strip_prefix("Key")
            .or_else(|| debug.strip_prefix("Digit"))
            .unwrap_or(&debug)
            .to_string(),
    }
}

/// A controller button's name, Xbox style (the most common labels on PC pads): "A", "LB",
/// "D-Up"... Bevy names buttons by position: `South` is A on Xbox and Cross on PlayStation.
pub fn pad_button_name(button: GamepadButton) -> String {
    use GamepadButton::*;
    match button {
        South => "A".into(),
        East => "B".into(),
        West => "X".into(),
        North => "Y".into(),
        LeftTrigger => "LB".into(),
        RightTrigger => "RB".into(),
        LeftTrigger2 => "LT".into(),
        RightTrigger2 => "RT".into(),
        Select => "Select".into(),
        Start => "Start".into(),
        Mode => "Home".into(),
        LeftThumb => "L3".into(),
        RightThumb => "R3".into(),
        DPadUp => "D-Up".into(),
        DPadDown => "D-Down".into(),
        DPadLeft => "D-Left".into(),
        DPadRight => "D-Right".into(),
        C => "C".into(),
        Z => "Z".into(),
        Other(n) => format!("Button {n}"),
    }
}

/// "elf" → "Elf".
fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::{CharacterId, StatusId};
    use crate::core::items::PotionKnowledge;
    use crate::core::tower::TowerPlan;

    fn run() -> RunState {
        RunState::new(
            1,
            CharacterId("wanderer"),
            TowerPlan::default(),
            PotionKnowledge::default(),
        )
    }

    #[test]
    fn times() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3725.0), "1:02:05");
        assert_eq!(format_time(f32::NAN), "0:00");
    }

    #[test]
    fn statuses_show_charges_or_time() {
        let mut status = ActiveStatus {
            status: StatusId("poisoned_blade"),
            remaining_secs: 30.0,
            potency: 1.0,
            charges: Some(5),
        };
        assert_eq!(status_label("Poisoned Blade", &status), "Poisoned Blade x5");
        status.charges = None;
        status.remaining_secs = 3.2;
        assert_eq!(status_label("Burning", &status), "Burning 4s");
        status.remaining_secs = 250.0;
        assert_eq!(status_label("Well Fed", &status), "Well Fed 5m");
    }

    /// The base game's item registry, built the way the game builds it.
    fn item_registry() -> Registry<ItemDef> {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            crate::core::CorePlugin,
            crate::content::BaseContentPlugin,
        ));
        app.world_mut()
            .remove_resource::<Registry<ItemDef>>()
            .expect("core creates the registry")
    }

    #[test]
    fn potions_and_runes_hide_their_names() {
        use crate::content::abilities::POWER_STRIKE;
        use crate::content::items::{HEALING_POTION, RUNE_POWER_STRIKE};

        let items = item_registry();
        let potion = items.get(HEALING_POTION).unwrap();
        let mut run = run();
        assert_eq!(
            item_display_name(potion, Some(&run)),
            UNIDENTIFIED_POTION_NAME
        );
        assert_eq!(item_display_name(potion, None), UNIDENTIFIED_POTION_NAME);
        assert_eq!(
            item_display_color(potion, Some(&run)),
            Some(UNIDENTIFIED_POTION_COLOR)
        );
        run.potions.identified.insert(HEALING_POTION);
        assert_eq!(item_display_name(potion, Some(&run)), potion.name);
        assert_ne!(
            item_display_color(potion, Some(&run)),
            Some(UNIDENTIFIED_POTION_COLOR)
        );

        let rune = items.get(RUNE_POWER_STRIKE).unwrap();
        assert_eq!(item_display_name(rune, Some(&run)), UNREAD_RUNE_NAME);
        run.known_abilities.insert(POWER_STRIKE);
        assert_eq!(item_display_name(rune, Some(&run)), rune.name);
        assert_eq!(item_display_color(rune, Some(&run)), None);
    }

    #[test]
    fn floor_labels() {
        assert_eq!(floor_label(0, Some(FloorKind::Hub), None), "Floor 0 - Hub");
        assert_eq!(
            floor_label(3, Some(FloorKind::Normal), Some("Verdant Ruins")),
            "Floor 3 - Verdant Ruins"
        );
        assert_eq!(
            floor_label(10, Some(FloorKind::Boss), Some("x")),
            "Floor 10 - Boss"
        );
        assert_eq!(floor_label(4, None, None), "Floor 4");
    }

    #[test]
    fn key_names() {
        assert_eq!(key_name(KeyCode::KeyQ), "Q");
        assert_eq!(key_name(KeyCode::Digit3), "3");
        assert_eq!(key_name(KeyCode::Escape), "Esc");
        assert_eq!(key_name(KeyCode::F9), "F9");
    }
}
