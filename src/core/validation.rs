//! Content validation: catches content mistakes (typos in IDs, broken rune slot rules...)
//! when the game starts, and in `cargo test` for the base content.

use bevy::prelude::*;

use super::abilities::{AbilityDef, AbilityFits};
use super::arena::{ArenaDef, ArenaLayout};
use super::audio::SoundDef;
use super::biomes::{BiomeDef, GatherableDef, Habitat};
use super::ids::{ItemId, ModelId, SoundId};
use super::items::{ItemDef, ItemKind, armor_slots_valid, weapon_slots_valid};
use super::models::ModelDef;
use super::monsters::{CharacterDef, MonsterDef, MonsterRank, monsters_for};
use super::races::{AppearanceDef, RaceDef};
use super::registry::Registry;
use super::skills::{SkillCategory, SkillDef};
use super::stats::Requirement;
use super::status::{Effect, StatusBehavior, StatusDef};
use super::tower::TOTAL_FLOORS;

/// Returns every problem found in the registered content (empty = all good).
pub fn validate_content(world: &World) -> Vec<String> {
    let mut errors = Vec::new();
    let items = world.resource::<Registry<ItemDef>>();
    let skills = world.resource::<Registry<SkillDef>>();
    let statuses = world.resource::<Registry<StatusDef>>();
    let monsters = world.resource::<Registry<MonsterDef>>();
    let biomes = world.resource::<Registry<BiomeDef>>();
    let characters = world.resource::<Registry<CharacterDef>>();
    let models = world.resource::<Registry<ModelDef>>();
    let abilities = world.resource::<Registry<AbilityDef>>();
    let sounds = world.resource::<Registry<SoundDef>>();
    let gatherables = world.resource::<Registry<GatherableDef>>();
    let arenas = world.resource::<Registry<ArenaDef>>();
    let races = world.resource::<Registry<RaceDef>>();
    let appearances = world.resource::<Registry<AppearanceDef>>();

    let check_model = |owner: &str, model: ModelId, errors: &mut Vec<String>| {
        if !models.contains(model) {
            errors.push(format!("{owner}: unknown model {model}"));
        }
    };
    let check_item = |owner: &str, item: ItemId, errors: &mut Vec<String>| {
        if !items.contains(item) {
            errors.push(format!("{owner}: unknown item {item}"));
        }
    };
    let check_effects = |owner: &str, effects: &[Effect], errors: &mut Vec<String>| {
        for effect in effects {
            if let Effect::ApplyStatus { status, .. } = effect
                && !statuses.contains(*status)
            {
                errors.push(format!("{owner}: unknown status {status}"));
            }
        }
    };
    let is_proficiency = |skill| {
        skills
            .get(skill)
            .is_some_and(|s| s.category == SkillCategory::Proficiency)
    };

    for item in items.iter() {
        let owner = format!("item {}", item.id);
        check_model(&owner, item.model, &mut errors);
        match &item.kind {
            ItemKind::Weapon(weapon) => {
                if !weapon_slots_valid(weapon.active_slots, weapon.passive_slots) {
                    errors.push(format!(
                        "{owner}: weapons allow up to 2 active + 1 passive slots, with active >= passive (got {} + {})",
                        weapon.active_slots, weapon.passive_slots
                    ));
                }
                if !is_proficiency(weapon.proficiency) {
                    errors.push(format!(
                        "{owner}: {} is not a proficiency skill",
                        weapon.proficiency
                    ));
                }
                for upgrade in weapon.upgrades_to {
                    check_item(&owner, *upgrade, &mut errors);
                }
                if item.max_stack != 1 {
                    errors.push(format!("{owner}: weapons can't stack"));
                }
            }
            ItemKind::Armor(armor) => {
                if !armor_slots_valid(armor.active_slots, armor.passive_slots) {
                    errors.push(format!(
                        "{owner}: armor allows up to 2 active + 3 passive slots, with passive >= active (got {} + {})",
                        armor.active_slots, armor.passive_slots
                    ));
                }
                if item.max_stack != 1 {
                    errors.push(format!("{owner}: armor can't stack"));
                }
            }
            ItemKind::Rune(rune) => {
                if !abilities.contains(rune.ability) {
                    errors.push(format!("{owner}: unknown ability {}", rune.ability));
                }
            }
            ItemKind::Backpack { .. } => {
                if item.max_stack != 1 {
                    errors.push(format!("{owner}: backpacks can't stack"));
                }
            }
            ItemKind::Potion(potion) => {
                check_effects(&owner, potion.drink, &mut errors);
                check_effects(&owner, potion.thrown, &mut errors);
                check_effects(&owner, potion.coating, &mut errors);
            }
            ItemKind::Food { effects }
            | ItemKind::Tool { effects, .. }
            | ItemKind::Special { effects } => {
                check_effects(&owner, effects, &mut errors);
            }
            ItemKind::Material | ItemKind::Ingredient | ItemKind::Key(_) => {}
        }
    }

    for status in statuses.iter() {
        if let StatusBehavior::OnHitApply {
            status: applied, ..
        } = status.behavior
            && !statuses.contains(applied)
        {
            errors.push(format!(
                "status {}: applies unknown status {applied}",
                status.id
            ));
        }
    }

    for item in items.iter() {
        check_requirements(
            &format!("item {}", item.id),
            item.requirements,
            (skills, races),
            &mut errors,
        );
    }

    for ability in abilities.iter() {
        let owner = format!("ability {}", ability.id);
        if let AbilityFits::Weapon(family) = ability.fits
            && !is_proficiency(family)
        {
            errors.push(format!("{owner}: fits unknown weapon family {family}"));
        }
        check_requirements(&owner, ability.requirements, (skills, races), &mut errors);
    }

    for monster in monsters.iter() {
        let owner = format!("monster {}", monster.id);
        check_model(&owner, monster.model, &mut errors);
        for drop in monster.drops {
            check_item(&owner, *drop, &mut errors);
        }
    }

    let check_habitats = |owner: &str, habitats: &[Habitat], errors: &mut Vec<String>| {
        for habitat in habitats {
            if !biomes.contains(habitat.biome) {
                errors.push(format!("{owner}: lives in unknown biome {}", habitat.biome));
            }
        }
    };
    for monster in monsters.iter() {
        if let Err(e) = monster.motion.validate() {
            errors.push(format!("monster {}: {e}", monster.id));
        }
        for minion in monster.minions {
            if !monsters.contains(*minion) {
                errors.push(format!("monster {}: unknown minion {minion}", monster.id));
            }
        }
    }
    for character in characters.iter() {
        if let Err(e) = character.motion.validate() {
            errors.push(format!("character {}: {e}", character.id));
        }
    }
    for monster in monsters.iter() {
        check_habitats(
            &format!("monster {}", monster.id),
            monster.habitats,
            &mut errors,
        );
    }
    for gatherable in gatherables.iter() {
        let owner = format!("gatherable {}", gatherable.item);
        check_habitats(&owner, gatherable.habitats, &mut errors);
        check_model(&owner, gatherable.model, &mut errors);
        if gatherable.amount == 0 {
            errors.push(format!("{owner}: gives nothing (amount 0)"));
        }
        match items.get(gatherable.item).map(|def| &def.kind) {
            Some(ItemKind::Ingredient) => {}
            Some(_) => errors.push(format!("{owner}: item is not an ingredient")),
            None => errors.push(format!("{owner}: unknown item")),
        }
    }

    // Every boss needs a valid hand-designed arena.
    for monster in monsters.iter().filter(|m| m.rank == MonsterRank::Boss) {
        if !arenas.contains(monster.id) {
            errors.push(format!(
                "boss {}: no arena (register an ArenaDef)",
                monster.id
            ));
        }
    }
    for arena in arenas.iter() {
        let owner = format!("arena of {}", arena.boss);
        match monsters.get(arena.boss) {
            Some(m) if m.rank == MonsterRank::Boss => {}
            Some(_) => errors.push(format!("{owner}: not a boss")),
            None => errors.push(format!("{owner}: unknown monster")),
        }
        if let Err(e) = ArenaLayout::parse(arena.layout) {
            errors.push(format!("{owner}: {e}"));
        }
    }

    // Sounds, and everything that refers to one.
    for sound in sounds.iter() {
        if let Err(e) = sound.validate() {
            errors.push(format!("sound {}: {e}", sound.id));
        }
    }
    let check_sound = |owner: &str, sound: Option<SoundId>, errors: &mut Vec<String>| {
        if let Some(sound) = sound
            && !sounds.contains(sound)
        {
            errors.push(format!("{owner}: unknown sound {sound}"));
        }
    };
    for biome in biomes.iter() {
        let owner = format!("biome {}", biome.id);
        if let Err(e) = biome.layout.validate() {
            errors.push(format!("{owner}: {e}"));
        }
        if let Err(e) = biome.palette.validate() {
            errors.push(format!("{owner}: {e}"));
        }
        if biome.terrain_style.is_empty() {
            errors.push(format!("{owner}: terrain_style is empty"));
        }
        check_sound(&owner, biome.music, &mut errors);
        check_sound(&owner, biome.ambience, &mut errors);
    }
    for monster in monsters.iter() {
        let owner = format!("monster {}", monster.id);
        for sound in [
            monster.sounds.attack,
            monster.sounds.hurt,
            monster.sounds.death,
        ] {
            check_sound(&owner, sound, &mut errors);
        }
    }

    // Every biome needs at least one normal monster on every floor it can appear on.
    for biome in biomes.iter().filter(|b| !b.arena_only) {
        let last = biome.max_depth.unwrap_or(TOTAL_FLOORS).min(TOTAL_FLOORS);
        for depth in biome.min_depth.max(1)..=last {
            if monsters_for(monsters, biome.id, depth, &[MonsterRank::Normal]).is_empty() {
                errors.push(format!(
                    "biome {}: no monsters live there on floor {depth}",
                    biome.id
                ));
                break;
            }
        }
    }

    for race in races.iter() {
        if let Err(e) = race.validate() {
            errors.push(format!("race {}: {e}", race.id));
        }
    }

    for appearance in appearances.iter() {
        let owner = format!("appearance of {} for {}", appearance.item, appearance.body);
        match items.get(appearance.item).map(|def| &def.kind) {
            Some(ItemKind::Armor(_) | ItemKind::Backpack { .. }) => {}
            Some(_) => errors.push(format!("{owner}: only armor and backpacks are worn")),
            None => errors.push(format!("{owner}: unknown item")),
        }
        if !races.iter().any(|race| race.body == appearance.body) {
            errors.push(format!("{owner}: no race has this body type"));
        }
        check_model(&owner, appearance.model, &mut errors);
    }

    for character in characters.iter() {
        if !races.contains(character.race) {
            errors.push(format!(
                "character {}: unknown race {}",
                character.id, character.race
            ));
        }
        check_model(
            &format!("character {}", character.id),
            character.model,
            &mut errors,
        );
    }
    if characters.is_empty() {
        errors.push("no characters registered".into());
    }

    errors
}

fn check_requirements(
    owner: &str,
    requirements: &[Requirement],
    (skills, races): (&Registry<SkillDef>, &Registry<RaceDef>),
    errors: &mut Vec<String>,
) {
    for requirement in requirements {
        match *requirement {
            Requirement::Skill(skill, _) if !skills.contains(skill) => {
                errors.push(format!("{owner}: requires unknown skill {skill}"));
            }
            Requirement::Race(race) if !races.contains(race) => {
                errors.push(format!("{owner}: requires unknown race {race}"));
            }
            _ => {}
        }
    }
}

/// Startup system: logs every content problem.
pub fn log_content_errors(world: &World) {
    for error in validate_content(world) {
        error!("content error: {error}");
    }
}
