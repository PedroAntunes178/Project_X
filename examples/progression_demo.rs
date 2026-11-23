//! Progression demo: grant XP with the keyboard and watch skills, stats and bonuses change.
//!
//! `cargo run --example progression_demo`
//!
//! Keys (hold Shift for ×10):
//! - `1`..`9`: +50 XP to a skill (Foraging, Potion Making, Cooking, Rune Reading, Rune Inscribing,
//!   Sword, Staff, Light Armor, Heavy Armor).
//! - `Z X C V B`: +20 XP to Strength, Toughness, Agility, Dexterity, Magic.
//! - `H`: you hit the training dummy (Sword/Staff XP, with diminishing returns per enemy).
//! - `J`: the dummy hits you for 10 (Toughness + armor proficiency XP).
//! - `K`: kill the dummy (kill XP); a fresh one appears.
//! - `Up` / `Down`: dummy level ±1 (weak enemies give little XP: `difficulty::xp_scale`).
//! - `W`: switch weapon (Sword / Staff). `A`: switch armor (light / heavy).
//! - `R`: reset the character.
//!
//! Level-ups are also logged to the console.
//!
//! `SCREENSHOT=out.png cargo run --example progression_demo` grants some sample XP, saves a
//! screenshot and quits (handy to check the demo without a keyboard).

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::content::BaseContentPlugin;
use project_x::content::items::{IRON_MAIL, STAFF_ITEM, SWORD_ITEM, TRAVELER_GARB};
use project_x::content::skills::{
    COOKING, FORAGING, HEAVY_ARMOR, LIGHT_ARMOR, POTION_MAKING, RUNE_INSCRIBING, RUNE_READING,
    STAFF, SWORD,
};
use project_x::core::CorePlugin;
use project_x::core::components::{Level, Player};
use project_x::core::ids::{ItemId, SkillId};
use project_x::core::items::{Equipment, ItemDef, ItemInstance};
use project_x::core::messages::{DamageDealt, DamageKind, EntityDied, SkillXpGained, StatXpGained};
use project_x::core::registry::Registry;
use project_x::core::skills::{SkillDef, Skills, xp_to_next_level};
use project_x::core::states::AppState;
use project_x::core::stats::{Stat, Stats, grade, stat_xp_to_next_point};
use project_x::progression::api::SkillLeveledUp;
use project_x::progression::{self as prog, ProgressionPlugin, XpFatigue};

/// Skills in key order (`1` = Foraging ... `9` = Heavy Armor).
const SKILLS: [SkillId; 9] = [
    FORAGING,
    POTION_MAKING,
    COOKING,
    RUNE_READING,
    RUNE_INSCRIBING,
    SWORD,
    STAFF,
    LIGHT_ARMOR,
    HEAVY_ARMOR,
];
const SKILL_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];
const STAT_KEYS: [KeyCode; 5] = [
    KeyCode::KeyZ,
    KeyCode::KeyX,
    KeyCode::KeyC,
    KeyCode::KeyV,
    KeyCode::KeyB,
];
/// The demo character's base health (like `CharacterDef::max_health`).
const BASE_HEALTH: f32 = 100.0;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ProgressionPlugin))
        // Skip the menus: progression only runs while in a run (and not paused).
        .insert_state(AppState::InRun)
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (keyboard, log_level_ups, show_status, screenshot_and_quit),
        )
        .run();
}

/// The training dummy you hit and get hit by.
#[derive(Component)]
struct Dummy;

/// The text panel.
#[derive(Component)]
struct StatusText;

fn setup(mut commands: Commands, items: Res<Registry<ItemDef>>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Text::new(""),
        TextFont::from_font_size(15.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
        StatusText,
    ));

    // Progression adds `Skills`, `Level` and `XpFatigue` by itself when `Player` is added.
    commands.spawn((
        Player,
        Stats::new([10; 5]),
        Equipment {
            weapon: Some(instance(&items, SWORD_ITEM)),
            armor: Some(instance(&items, TRAVELER_GARB)),
            backpack: None,
        },
    ));
    commands.spawn((Dummy, Level(1)));
}

fn instance(items: &Registry<ItemDef>, item: ItemId) -> ItemInstance {
    ItemInstance::from_def(items.get(item).expect("base content item"))
}

/// Turns key presses into the same messages the real game modules would send.
#[allow(clippy::too_many_arguments)]
fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    items: Res<Registry<ItemDef>>,
    mut commands: Commands,
    mut player: Query<(Entity, &mut Equipment), With<Player>>,
    mut dummy: Query<(Entity, &mut Level), With<Dummy>>,
    mut skill_xp: MessageWriter<SkillXpGained>,
    mut stat_xp: MessageWriter<StatXpGained>,
    mut damage: MessageWriter<DamageDealt>,
    mut deaths: MessageWriter<EntityDied>,
) {
    let Ok((me, mut equipment)) = player.single_mut() else {
        return;
    };
    let Ok((dummy, mut dummy_level)) = dummy.single_mut() else {
        return;
    };
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let times = if shift { 10.0 } else { 1.0 };

    for (key, skill) in SKILL_KEYS.iter().zip(SKILLS) {
        if keys.just_pressed(*key) {
            skill_xp.write(SkillXpGained {
                entity: me,
                skill,
                amount: 50.0 * times,
                source: None,
            });
        }
    }
    for (key, stat) in STAT_KEYS.iter().zip(Stat::ALL) {
        if keys.just_pressed(*key) {
            stat_xp.write(StatXpGained {
                entity: me,
                stat,
                amount: 20.0 * times,
                source: None,
            });
        }
    }
    if keys.just_pressed(KeyCode::KeyH) {
        damage.write(DamageDealt {
            source: Some(me),
            target: dummy,
            amount: 5.0,
            kind: DamageKind::Attack,
        });
    }
    if keys.just_pressed(KeyCode::KeyJ) {
        damage.write(DamageDealt {
            source: Some(dummy),
            target: me,
            amount: 10.0,
            kind: DamageKind::Attack,
        });
    }
    if keys.just_pressed(KeyCode::KeyK) {
        deaths.write(EntityDied {
            entity: dummy,
            killer: Some(me),
            position: Vec3::ZERO,
        });
        let level = dummy_level.0;
        commands.entity(dummy).despawn();
        commands.spawn((Dummy, Level(level)));
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        dummy_level.0 += 1;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        dummy_level.0 = dummy_level.0.saturating_sub(1).max(1);
    }
    if keys.just_pressed(KeyCode::KeyW) {
        let is_sword = equipment
            .weapon
            .as_ref()
            .is_some_and(|w| w.item == SWORD_ITEM);
        let next = if is_sword { STAFF_ITEM } else { SWORD_ITEM };
        equipment.weapon = Some(instance(&items, next));
    }
    if keys.just_pressed(KeyCode::KeyA) {
        let is_light = equipment
            .armor
            .as_ref()
            .is_some_and(|a| a.item == TRAVELER_GARB);
        let next = if is_light { IRON_MAIL } else { TRAVELER_GARB };
        equipment.armor = Some(instance(&items, next));
    }
    if keys.just_pressed(KeyCode::KeyR) {
        commands.entity(me).insert((
            Skills::default(),
            Stats::new([10; 5]),
            Level(1),
            XpFatigue::default(),
        ));
    }
}

fn log_level_ups(mut level_ups: MessageReader<SkillLeveledUp>, skills: Res<Registry<SkillDef>>) {
    for up in level_ups.read() {
        let name = skills.get(up.skill).map_or(up.skill.0, |def| def.name);
        info!("LEVEL UP! {name} is now level {}", up.new_level);
    }
}

/// Rewrites the text panel every frame (cheap enough for a demo).
fn show_status(
    player: Query<(&Skills, &Stats, &Level, &Equipment, &XpFatigue), With<Player>>,
    dummy: Query<(Entity, &Level), With<Dummy>>,
    defs: Res<Registry<SkillDef>>,
    mut text: Query<&mut Text, With<StatusText>>,
) {
    let (Ok((skills, stats, level, equipment, fatigue)), Ok(mut text)) =
        (player.single(), text.single_mut())
    else {
        return;
    };
    let lvl = |skill| skills.level(skill);
    let eff = |stat| stats.effective(stat);
    let mut s = String::new();
    // `writeln!` on a String can't fail, hence the `ok()`.
    use std::fmt::Write;

    writeln!(
        s,
        "CHARACTER LEVEL {}  (average of the 3 best skills)\n",
        level.0
    )
    .ok();
    writeln!(s, "SKILLS            lvl   xp / next").ok();
    for (i, skill) in SKILLS.iter().enumerate() {
        let progress = skills.get(*skill);
        let name = defs.get(*skill).map_or(skill.0, |d| d.name);
        writeln!(
            s,
            "[{}] {name:<15}{:>3}  {:>6.1} / {:.0}",
            i + 1,
            progress.level,
            progress.xp,
            xp_to_next_level(progress.level)
        )
        .ok();
    }

    writeln!(s, "\nSTATS              value  grade  xp / next").ok();
    for (key, stat) in ["Z", "X", "C", "V", "B"].iter().zip(Stat::ALL) {
        let p = stats.trained[stat.index()];
        writeln!(
            s,
            "[{key}] {:<14}{:>5}    {}    {:>5.1} / {:.1}",
            stat.name(),
            p.value,
            grade(p.value),
            p.xp,
            stat_xp_to_next_point(p.value)
        )
        .ok();
    }

    let weapon = equipment.weapon.as_ref().map_or("none", |w| w.item.0);
    let armor = equipment.armor.as_ref().map_or("none", |a| a.item.0);
    writeln!(s, "\nEQUIPPED  weapon: {weapon} [W]   armor: {armor} [A]").ok();
    if let Ok((dummy, dummy_level)) = dummy.single() {
        let repeat = fatigue
            .sources
            .get(&dummy)
            .map_or(1.0, |m| prog::repeat_multiplier(m.fatigue));
        writeln!(
            s,
            "DUMMY     level {} [Up/Down]  xp_scale x{:.2}  repeat x{:.2}   [H] hit  [J] get hit  [K] kill",
            dummy_level.0,
            project_x::core::difficulty::xp_scale(dummy_level.0, level.0),
            repeat
        )
        .ok();
    }

    let blind = prog::blind_inscribe_chances(1, lvl(RUNE_READING), lvl(RUNE_INSCRIBING));
    writeln!(s, "\nSKILL BONUSES").ok();
    writeln!(
        s,
        "  foraging yield +{:.0}%",
        100.0 * prog::foraging_yield_bonus(lvl(FORAGING))
    )
    .ok();
    writeln!(
        s,
        "  brew failure  tier1 {:.0}%  tier2 {:.0}%   potion quality t1 x{:.2}",
        100.0 * prog::brew_failure_chance(lvl(POTION_MAKING), 1),
        100.0 * prog::brew_failure_chance(lvl(POTION_MAKING), 2),
        prog::potion_quality(lvl(POTION_MAKING), 1)
    )
    .ok();
    writeln!(
        s,
        "  cooking quality t1 x{:.2}",
        prog::cooking_quality(lvl(COOKING), 1)
    )
    .ok();
    writeln!(
        s,
        "  rune reading mishap  tier2 {:.0}%  tier3 {:.0}%",
        100.0 * prog::rune_reading_mishap_chance(lvl(RUNE_READING), 2),
        100.0 * prog::rune_reading_mishap_chance(lvl(RUNE_READING), 3)
    )
    .ok();
    writeln!(
        s,
        "  rune ink cost  tier1 {}  tier2 {}  tier3 {}   inscribing tier2 {:.0}%",
        prog::rune_ink_cost(1, lvl(RUNE_INSCRIBING)),
        prog::rune_ink_cost(2, lvl(RUNE_INSCRIBING)),
        prog::rune_ink_cost(3, lvl(RUNE_INSCRIBING)),
        100.0 * prog::inscribing_success(lvl(RUNE_INSCRIBING), 2)
    )
    .ok();
    writeln!(
        s,
        "  blind inscribe tier1: success {:.0}%  shatter {:.0}%  backfire {:.0}%  curse {:.0}%",
        100.0 * blind.success,
        100.0 * blind.shatter,
        100.0 * blind.backfire,
        100.0 * blind.curse
    )
    .ok();
    writeln!(
        s,
        "  weapon damage  sword x{:.2}  staff x{:.2}   armor  light x{:.2}  heavy x{:.2}",
        prog::weapon_damage_multiplier(lvl(SWORD)),
        prog::weapon_damage_multiplier(lvl(STAFF)),
        prog::armor_bonus(lvl(LIGHT_ARMOR)),
        prog::armor_bonus(lvl(HEAVY_ARMOR))
    )
    .ok();

    writeln!(s, "\nSTAT BONUSES (effective stats)").ok();
    writeln!(
        s,
        "  max health {:.0} (base {BASE_HEALTH})   damage reduction {:.1}%",
        prog::max_health(BASE_HEALTH, eff(Stat::Toughness)),
        100.0 * prog::damage_reduction(eff(Stat::Toughness))
    )
    .ok();
    writeln!(
        s,
        "  move speed x{:.3}   attack cooldown x{:.3}   melee damage x{:.3}",
        prog::move_speed_multiplier(eff(Stat::Agility)),
        prog::attack_cooldown_multiplier(eff(Stat::Agility)),
        prog::melee_damage_multiplier(eff(Stat::Strength))
    )
    .ok();
    writeln!(
        s,
        "  spell power x{:.3}   spell cooldown x{:.3}",
        prog::spell_power_multiplier(eff(Stat::Magic)),
        prog::spell_cooldown_multiplier(eff(Stat::Magic))
    )
    .ok();
    writeln!(
        s,
        "  crit chance {:.1}%   aim spread {:.1} deg   throw range x{:.2}",
        100.0 * prog::crit_chance(eff(Stat::Dexterity)),
        prog::aim_spread_degrees(eff(Stat::Dexterity)),
        prog::throw_range_multiplier(eff(Stat::Dexterity))
    )
    .ok();
    writeln!(s, "\n[Shift] x10 XP   [R] reset").ok();

    text.0 = s;
}

/// With `SCREENSHOT=path`: grant sample XP, save a screenshot, quit.
fn screenshot_and_quit(
    mut commands: Commands,
    mut frame: Local<u32>,
    player: Query<Entity, With<Player>>,
    mut skill_xp: MessageWriter<SkillXpGained>,
    mut stat_xp: MessageWriter<StatXpGained>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    match *frame {
        30 => {
            let Ok(me) = player.single() else { return };
            for (skill, amount) in [(SWORD, 900.0), (POTION_MAKING, 400.0), (FORAGING, 150.0)] {
                skill_xp.write(SkillXpGained {
                    entity: me,
                    skill,
                    amount,
                    source: None,
                });
            }
            stat_xp.write(StatXpGained {
                entity: me,
                stat: Stat::Strength,
                amount: 300.0,
                source: None,
            });
        }
        90 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        150 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
