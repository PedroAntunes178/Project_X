//! Inventory + equipment demo: grant items and gold, equip/unequip, and watch weight,
//! encumbrance and requirements change. The text on screen is redrawn every frame from the
//! player's components; `P` also prints the inventory to the console.
//!
//! `cargo run --example inventory_demo`
//! `SCREENSHOT=out.png cargo run --example inventory_demo` plays a short scripted sequence
//! (sword, two iron mails, potions, gold, a strength potion), saves a screenshot and quits.
//!
//! The player starts with 10 in every stat. Things to try:
//! - `4` (Iron Mail, needs 12 Strength): equipped but *inactive*. `S` (+5 Strength potion)
//!   switches it on; `0` (potion wears off) switches it off again.
//! - `4` several times: encumbered above capacity, refused (and dropped) above 1.5x.
//!   `7` (Basic Backpack) raises capacity.
//! - `9` (Magic Pocket, needs 30 Magic): no capacity until `T` (train) a few times.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::content::BaseContentPlugin;
use project_x::content::items::{
    BASIC_BACKPACK, HEALING_POTION, IRON_KEY, IRON_MAIL, MAGIC_POCKET, RANGER_LEATHERS, RUNE_INK,
    STAFF_ITEM, STEEL_PLATE, SWORD_ITEM, TRAVELER_GARB, WARRIORS_PACK,
};
use project_x::content::races::HUMAN;
use project_x::content::skills::{HEAVY_ARMOR, LIGHT_ARMOR};
use project_x::core::CorePlugin;
use project_x::core::components::{Armor, Player, Race, Weapon};
use project_x::core::ids::ItemId;
use project_x::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemInstance};
use project_x::core::messages::{GoldGained, ItemConsumed, ItemGained};
use project_x::core::registry::Registry;
use project_x::core::skills::Skills;
use project_x::core::states::AppState;
use project_x::core::stats::{Stat, Stats, grade};
use project_x::inventory::api::Encumbered;
use project_x::inventory::bag::is_gear;
use project_x::inventory::gear::is_active;
use project_x::inventory::{
    ActiveGear, CarryLoad, DroppedItem, EquipSlot, InventoryPlugin, QuickSlots,
    api::{EquipIntent, UnequipIntent},
};

/// Keys that grant items, in the order shown on screen.
const GRANTS: [(KeyCode, ItemId, u32); 9] = [
    (KeyCode::Digit1, SWORD_ITEM, 1),
    (KeyCode::Digit2, STAFF_ITEM, 1),
    (KeyCode::Digit3, TRAVELER_GARB, 1),
    (KeyCode::Digit4, IRON_MAIL, 1),
    (KeyCode::Digit5, RANGER_LEATHERS, 1),
    (KeyCode::Digit6, STEEL_PLATE, 1),
    (KeyCode::Digit7, BASIC_BACKPACK, 1),
    (KeyCode::Digit8, WARRIORS_PACK, 1),
    (KeyCode::Digit9, MAGIC_POCKET, 1),
];

const HELP: &str = "\
1-9 grant gear (sword, staff, garb, iron mail, leathers, steel plate, 3 backpacks)
H 3 healing potions   R 5 rune ink   K iron key (floor 3)   G +25 gold
E equip first gear in bag   Z/X/C unequip weapon/armor/backpack   U use quick slot 1
S strength potion (+5)   0 potions wear off   T train all stats and armor skills   P print";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, InventoryPlugin))
        // Skip the menus: inventory systems only run in a run.
        .insert_state(AppState::InRun)
        .add_systems(Startup, setup)
        .add_systems(Update, (keyboard, show_inventory, scripted_screenshot))
        .run();
}

/// With `SCREENSHOT=path`: sends a few messages as if keys were pressed, then captures the
/// window and quits. Handy for checking the demo without a keyboard.
fn scripted_screenshot(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut players: Query<(Entity, &mut Stats), With<Player>>,
    mut gained: MessageWriter<ItemGained>,
    mut gold: MessageWriter<GoldGained>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    for (player, mut stats) in &mut players {
        match *frame {
            10 => {
                gained.write(ItemGained::stack(player, SWORD_ITEM, 1));
                gained.write(ItemGained::stack(player, IRON_MAIL, 2));
                gained.write(ItemGained::stack(player, HEALING_POTION, 3));
                gained.write(ItemGained::stack(player, MAGIC_POCKET, 1));
                gold.write(GoldGained {
                    entity: player,
                    amount: 25,
                });
            }
            // A strength potion: Iron Mail (needs 12 Strength) switches on.
            40 => stats.status[Stat::Strength.index()] = 5.0,
            _ => {}
        }
    }
    match *frame {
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

#[derive(Component)]
struct InfoText;

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Player,
        Inventory::default(),
        Equipment::default(),
        Gold::default(),
        Stats::new([10; 5]),
        Skills::default(),
        // Race requirements (rare racial items) are checked against this.
        Race(HUMAN),
        Transform::default(),
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(15.0)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
        InfoText,
    ));
}

/// Turns key presses into the same messages other modules would send (loot, potions, the
/// inventory window...). Runs in `Update`; the inventory's `FixedUpdate` systems pick them up.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    registry: Res<Registry<ItemDef>>,
    mut players: Query<
        (
            Entity,
            &Inventory,
            &mut Stats,
            &mut Skills,
            Option<&QuickSlots>,
        ),
        With<Player>,
    >,
    mut gained: MessageWriter<ItemGained>,
    mut gold: MessageWriter<GoldGained>,
    mut consumed: MessageWriter<ItemConsumed>,
    mut equip: MessageWriter<EquipIntent>,
    mut unequip: MessageWriter<UnequipIntent>,
) {
    // Query players and loop, even though the demo has one (co-op rule).
    for (player, inventory, mut stats, mut skills, quick_slots) in &mut players {
        for (key, item, amount) in GRANTS {
            if keys.just_pressed(key) {
                gained.write(ItemGained::stack(player, item, amount));
            }
        }
        if keys.just_pressed(KeyCode::KeyH) {
            gained.write(ItemGained::stack(player, HEALING_POTION, 3));
        }
        if keys.just_pressed(KeyCode::KeyR) {
            gained.write(ItemGained::stack(player, RUNE_INK, 5));
        }
        if keys.just_pressed(KeyCode::KeyK) {
            // A unique item with its own data: this key only works on floor 3.
            gained.write(ItemGained {
                instance: Some(ItemInstance {
                    bound_floor: Some(3),
                    ..ItemInstance::new(IRON_KEY)
                }),
                ..ItemGained::stack(player, IRON_KEY, 1)
            });
        }
        if keys.just_pressed(KeyCode::KeyG) {
            gold.write(GoldGained {
                entity: player,
                amount: 25,
            });
        }
        if keys.just_pressed(KeyCode::KeyE) {
            let gear_slot = inventory.slots.iter().position(|slot| match slot {
                InventorySlot::Unique(inst) => registry.get(inst.item).is_some_and(is_gear),
                InventorySlot::Stack { .. } => false,
            });
            match gear_slot {
                Some(index) => {
                    equip.write(EquipIntent {
                        entity: player,
                        inventory_slot: index,
                    });
                }
                None => info!("no gear in the bag"),
            }
        }
        for (key, slot) in [
            (KeyCode::KeyZ, EquipSlot::Weapon),
            (KeyCode::KeyX, EquipSlot::Armor),
            (KeyCode::KeyC, EquipSlot::Backpack),
        ] {
            if keys.just_pressed(key) {
                unequip.write(UnequipIntent {
                    entity: player,
                    slot,
                });
            }
        }
        if keys.just_pressed(KeyCode::KeyU) {
            // Stand-in for the effects module: it applies the potion, then sends `ItemConsumed`.
            match quick_slots.and_then(|q| q.get(0)) {
                Some(item) if inventory.has(item, 1) => {
                    consumed.write(ItemConsumed {
                        entity: player,
                        item,
                    });
                }
                _ => info!("quick slot 1 is empty"),
            }
        }
        // Stand-ins for the effects (status bonuses) and progression (training) modules.
        if keys.just_pressed(KeyCode::KeyS) {
            stats.status[Stat::Strength.index()] += 5.0;
        }
        if keys.just_pressed(KeyCode::Digit0) {
            stats.status = [0.0; 5];
        }
        if keys.just_pressed(KeyCode::KeyT) {
            for progress in &mut stats.trained {
                progress.value += 5;
            }
            skills.get_mut(LIGHT_ARMOR).level += 1;
            skills.get_mut(HEAVY_ARMOR).level += 1;
        }
        if keys.just_pressed(KeyCode::KeyP) {
            for (i, slot) in inventory.slots.iter().enumerate() {
                info!("bag[{i:2}] {slot:?}");
            }
        }
    }
}

/// Redraws the info text from the player's components.
#[allow(clippy::type_complexity)]
fn show_inventory(
    registry: Res<Registry<ItemDef>>,
    players: Query<
        (
            &Inventory,
            &Equipment,
            &Gold,
            &Stats,
            (&Skills, Option<&Race>),
            Option<&Weapon>,
            Option<&Armor>,
            Option<&ActiveGear>,
            Option<&CarryLoad>,
            Option<&QuickSlots>,
            Has<Encumbered>,
        ),
        With<Player>,
    >,
    dropped: Query<&DroppedItem>,
    mut text: Single<&mut Text, With<InfoText>>,
) {
    let mut out = format!("{HELP}\n\n");
    let name = |id: ItemId| registry.get(id).map_or(id.0, |def| def.name);

    for (
        inv,
        equipment,
        gold,
        stats,
        (skills, race),
        weapon,
        armor,
        active,
        load,
        quick,
        encumbered,
    ) in &players
    {
        let active = active.copied().unwrap_or_default();
        let load = load.copied().unwrap_or_default();
        out += &format!(
            "Gold {}   Weight {:.1} / {:.1} (limit {:.1}){}\n",
            gold.0,
            load.weight,
            load.capacity,
            load.capacity * project_x::core::stats::ENCUMBERED_LIMIT,
            if encumbered { "   ENCUMBERED" } else { "" }
        );
        if let Some(race) = race {
            out += &format!("Race: {}\n", race.0);
        }
        out += "Stats (effective = trained + gear + status):\n";
        for stat in Stat::ALL {
            let i = stat.index();
            out += &format!(
                "  {:<10} {} {:>5.1}  ({} {:+} {:+})\n",
                stat.name(),
                grade(stats.trained(stat)),
                stats.effective(stat),
                stats.trained(stat),
                stats.gear[i],
                stats.status[i]
            );
        }
        out += &format!(
            "Skills: light armor {}, heavy armor {}\n",
            skills.level(LIGHT_ARMOR),
            skills.level(HEAVY_ARMOR)
        );

        out += "Equipment:\n";
        for slot in EquipSlot::ALL {
            let item = slot.get(equipment).as_ref().map_or("-", |i| name(i.item));
            let state = match slot.get(equipment) {
                None => "",
                Some(_) if active.get(slot) => "",
                Some(_) => "  (INACTIVE: requirements not met)",
            };
            out += &format!("  {slot:?}: {item}{state}\n");
        }
        if let Some(weapon) = weapon {
            out += &format!(
                "  -> Weapon damage {:.0}, range {:.1}",
                weapon.0.damage, weapon.0.range
            );
        }
        if let Some(armor) = armor {
            out += &format!("   Armor {:.0}\n", armor.0);
        }

        out += &format!(
            "Bag ({}/{} slots):\n",
            inv.slots.len(),
            project_x::inventory::INVENTORY_SLOTS
        );
        for (i, slot) in inv.slots.iter().enumerate() {
            let line = match slot {
                InventorySlot::Stack { item, amount } => format!("{} x{amount}", name(*item)),
                InventorySlot::Unique(inst) => {
                    let mut line = name(inst.item).to_string();
                    if let Some(floor) = inst.bound_floor {
                        line += &format!(" (floor {floor})");
                    }
                    let slots = inst.active_inscriptions.len() + inst.passive_inscriptions.len();
                    if slots > 0 {
                        line += &format!(
                            " [{} active + {} passive rune slots]",
                            inst.active_inscriptions.len(),
                            inst.passive_inscriptions.len()
                        );
                    }
                    if let Some(def) = registry.get(inst.item)
                        && !is_active(def, stats, skills, race.map(|r| r.0))
                    {
                        line += " (requirements not met)";
                    }
                    line
                }
            };
            out += &format!("  {i:2}. {line}\n");
        }

        if let Some(quick) = quick {
            out += "Quick slots:";
            for i in 0..quick.0.len() {
                let item = quick.get(i).map_or("-", name);
                out += &format!("  [{}] {item}", i + 1);
            }
            out += "\n";
        }
    }

    let on_ground: Vec<String> = dropped
        .iter()
        .map(|d| format!("{} x{}", name(d.item), d.amount))
        .collect();
    if !on_ground.is_empty() {
        out += &format!("On the ground: {}\n", on_ground.join(", "));
    }
    text.0 = out;
}
