//! Bevy systems: read messages, call the pure rules in `bag` and `gear`, write components.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;

use super::bag::{self, INVENTORY_SLOTS};
use super::gear::{self, ActiveGear, EquipSlot};
use super::{
    AssignQuickSlotIntent, CarryLoad, DroppedItem, EquipIntent, QUICK_SLOT_COUNT, QuickSlots,
    UnequipIntent,
};
use crate::chests::api::{ground_marker, ground_model};
use crate::core::components::{Armor, Interactable, Model, Race, Weapon};
use crate::core::grid::FloorGrid;
use crate::core::ids::ItemId;
use crate::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemInstance};
use crate::core::messages::{FloorGenerated, GoldGained, InteractIntent, ItemConsumed, ItemGained};
use crate::core::models::ModelDef;
use crate::core::motion::facing_direction;
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::states::AppState;
use crate::core::stats::Stats;
use crate::inventory::api::{DropIntent, Encumbered, PickupRefusal, PickupRefused};
use crate::player::api::within_reach;

/// Query filter: characters with an inventory that don't have our components yet. A `type`
/// alias keeps the system signature readable (and clippy happy).
type NeedsInventoryComponents = (With<Inventory>, With<Equipment>, Without<QuickSlots>);

/// Gives every character with an inventory the components this module keeps up to date.
///
/// The player module spawns `Inventory` + `Equipment`; it shouldn't need to know about
/// `QuickSlots` & co. `Without<QuickSlots>` makes this a no-op once they exist.
pub(super) fn add_inventory_components(
    mut commands: Commands,
    new: Query<Entity, NeedsInventoryComponents>,
) {
    for entity in &new {
        commands.entity(entity).insert((
            QuickSlots::default(),
            CarryLoad::default(),
            ActiveGear::default(),
        ));
    }
}

/// `ItemConsumed` (sent by the effects module after a potion is drunk, food eaten...) → remove one.
pub(super) fn remove_consumed_items(
    mut consumed: MessageReader<ItemConsumed>,
    mut inventories: Query<&mut Inventory>,
) {
    for msg in consumed.read() {
        let Ok(mut inventory) = inventories.get_mut(msg.entity) else {
            warn!("ItemConsumed for {} which has no inventory", msg.entity);
            continue;
        };
        if !bag::remove(&mut inventory, msg.item, 1) {
            warn!("{} consumed {} but doesn't have one", msg.entity, msg.item);
        }
    }
}

pub(super) fn receive_gold(mut gained: MessageReader<GoldGained>, mut wallets: Query<&mut Gold>) {
    for msg in gained.read() {
        match wallets.get_mut(msg.entity) {
            Ok(mut gold) => gold.0 = gold.0.saturating_add(msg.amount),
            Err(_) => warn!("GoldGained for {} which has no Gold", msg.entity),
        }
    }
}

pub(super) fn handle_equip_intents(
    mut equips: MessageReader<EquipIntent>,
    mut unequips: MessageReader<UnequipIntent>,
    registry: Res<Registry<ItemDef>>,
    mut characters: Query<(&mut Inventory, &mut Equipment)>,
) {
    for msg in equips.read() {
        let Ok((mut inventory, mut equipment)) = characters.get_mut(msg.entity) else {
            continue;
        };
        match gear::equip(
            &mut inventory,
            &mut equipment,
            &registry,
            msg.inventory_slot,
        ) {
            Ok(slot) => debug!("{} equipped {slot:?}", msg.entity),
            Err(error) => warn!(
                "{} can't equip bag slot {}: {error:?}",
                msg.entity, msg.inventory_slot
            ),
        }
    }
    for msg in unequips.read() {
        let Ok((mut inventory, mut equipment)) = characters.get_mut(msg.entity) else {
            continue;
        };
        if let Err(error) = gear::unequip(&mut inventory, &mut equipment, msg.slot, INVENTORY_SLOTS)
        {
            warn!("{} can't unequip {:?}: {error:?}", msg.entity, msg.slot);
        }
    }
}

/// How far in front of the character a dropped item lands (world units): next to them, not
/// under their feet, so it is easy to see and to click.
const DROP_DISTANCE: f32 = 0.8;

/// `DropIntent` → the whole bag slot leaves the bag and lands on the ground next to the
/// character, as a `DroppedItem` anyone can pick up.
pub(super) fn handle_drop_intents(
    mut commands: Commands,
    mut intents: MessageReader<DropIntent>,
    registry: Res<Registry<ItemDef>>,
    models: Res<Registry<ModelDef>>,
    grid: Option<Res<FloorGrid>>,
    mut characters: Query<(&mut Inventory, &Transform)>,
) {
    for msg in intents.read() {
        let Ok((mut inventory, transform)) = characters.get_mut(msg.entity) else {
            continue;
        };
        if msg.inventory_slot >= inventory.slots.len() {
            warn!(
                "{} can't drop bag slot {}: it is empty",
                msg.entity, msg.inventory_slot
            );
            continue;
        }
        let dropped = match inventory.slots.remove(msg.inventory_slot) {
            InventorySlot::Stack { item, amount } => DroppedItem {
                item,
                amount,
                instance: None,
            },
            InventorySlot::Unique(instance) => DroppedItem {
                item: instance.item,
                amount: 1,
                instance: Some(instance),
            },
        };
        info!(
            "{} dropped {} x{}",
            msg.entity, dropped.item, dropped.amount
        );
        let at = drop_spot(transform, grid.as_deref());
        drop_on_ground(&mut commands, &registry, &models, at, dropped);
    }
}

/// Where an item dropped by a character lands: a step in front of them, on walkable ground of
/// the floor (`FloorGrid`); at their feet if there's none in front (a wall, the edge).
fn drop_spot(transform: &Transform, grid: Option<&FloorGrid>) -> Vec3 {
    let feet = transform.translation;
    let ahead = feet + facing_direction(transform) * DROP_DISTANCE;
    let Some(grid) = grid else {
        return ahead;
    };
    match grid.nearest_point(ahead) {
        Some(point) if grid.is_walkable(point) => {
            // On the ground there (it may be a step higher or lower), where the player clicked.
            let ground = grid.world_pos(point);
            Vec3::new(ahead.x, ground.y, ahead.z)
        }
        _ => feet,
    }
}

pub(super) fn handle_quick_slot_intents(
    mut intents: MessageReader<AssignQuickSlotIntent>,
    mut quick_slots: Query<&mut QuickSlots>,
) {
    for msg in intents.read() {
        if msg.quick_slot >= QUICK_SLOT_COUNT {
            warn!("quick slot {} doesn't exist", msg.quick_slot);
            continue;
        }
        if let Ok(mut slots) = quick_slots.get_mut(msg.entity) {
            // An item lives in at most one quick slot: binding it again moves it.
            if let Some(item) = msg.item {
                for slot in slots.0.iter_mut().filter(|s| **s == Some(item)) {
                    *slot = None;
                }
            }
            slots.0[msg.quick_slot] = msg.item;
        }
    }
}

/// Re-checks equipped items' requirements every tick (stats change all the time: training,
/// potions wearing off...) and writes what the active items give into `Stats::gear`, `Weapon`,
/// `Armor` and `ActiveGear`.
///
/// Only writes when something actually changed. Bevy's change detection (`Changed<T>`) marks a
/// component as changed whenever it is borrowed mutably and written, even with the same value,
/// so blind writes every tick would make `Changed<Stats>` always true for everyone.
#[allow(clippy::type_complexity)]
pub(super) fn sync_gear(
    mut commands: Commands,
    registry: Res<Registry<ItemDef>>,
    mut characters: Query<(
        Entity,
        &Equipment,
        &mut Stats,
        Option<&Skills>,
        Option<&Race>,
        Option<&mut Weapon>,
        Option<&mut Armor>,
        &mut ActiveGear,
    )>,
) {
    let no_skills = Skills::default();
    for (entity, equipment, mut stats, skills, race, weapon, armor, mut active) in &mut characters {
        let summary = gear::summarize_gear(
            equipment,
            &registry,
            &stats,
            skills.unwrap_or(&no_skills),
            race.map(|r| r.0),
        );

        if stats.gear != summary.stat_bonuses {
            stats.gear = summary.stat_bonuses;
        }
        match weapon {
            Some(mut weapon) if weapon.0 != summary.weapon => weapon.0 = summary.weapon,
            Some(_) => {}
            None => {
                commands.entity(entity).insert(Weapon(summary.weapon));
            }
        }
        match armor {
            Some(mut armor) if armor.0 != summary.armor => armor.0 = summary.armor,
            Some(_) => {}
            None => {
                commands.entity(entity).insert(Armor(summary.armor));
            }
        }

        // Log items switching on/off: useful while testing requirements.
        for slot in EquipSlot::ALL {
            if active.get(slot) != summary.active.get(slot)
                && let Some(instance) = slot.get(equipment)
            {
                let state = if summary.active.get(slot) {
                    "active"
                } else {
                    "inactive (requirements not met)"
                };
                info!("{entity}: {} is now {state}", instance.item);
            }
        }
        // `set_if_neq` = "assign only if different", for the change detection reason above.
        active.set_if_neq(summary.active);
    }
}

/// The parts of a character that receiving an item reads or changes.
///
/// `#[derive(QueryData)]` bundles several components into one named struct, so systems can
/// write `Query<Receiver>` and use `r.inventory` instead of a long tuple. `mutable` is needed
/// because some fields are `&mut`; the query then hands out `ReceiverItem`s (the generated
/// type with the actual references).
#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct Receiver {
    inventory: &'static mut Inventory,
    equipment: &'static mut Equipment,
    stats: &'static Stats,
    skills: Option<&'static Skills>,
    race: Option<&'static Race>,
    quick_slots: Option<&'static mut QuickSlots>,
    transform: Option<&'static Transform>,
}

/// What happened when giving items to a character.
struct Given {
    /// Didn't fit in the bag (no free slot / stack room).
    no_room: u32,
    /// Would have gone above `ENCUMBERED_LIMIT` × capacity.
    too_heavy: u32,
}

impl Given {
    fn overflow(&self) -> u32 {
        self.no_room + self.too_heavy
    }

    /// The fact to announce when something didn't fit (`None` if everything did).
    fn refusal(&self, entity: Entity, item: ItemId) -> Option<PickupRefused> {
        let reason = if self.too_heavy > 0 {
            PickupRefusal::TooHeavy
        } else if self.no_room > 0 {
            PickupRefusal::NoRoom
        } else {
            return None;
        };
        Some(PickupRefused {
            entity,
            item,
            amount: self.overflow(),
            reason,
        })
    }
}

/// Weight check, then `gear::receive` (equip into an empty slot or add to the bag), then quick
/// slot auto-assignment. Shared by `ItemGained` and picking up dropped items.
fn give(
    r: &mut ReceiverItem,
    registry: &Registry<ItemDef>,
    item: ItemId,
    amount: u32,
    instance: Option<ItemInstance>,
) -> Given {
    let Some(def) = registry.get(item) else {
        warn!("unknown item {item}");
        return Given {
            no_room: amount,
            too_heavy: 0,
        };
    };
    let no_skills = Skills::default();
    let skills = r.skills.unwrap_or(&no_skills);
    let weight = bag::carried_weight(&r.inventory, &r.equipment, registry);
    let race = r.race.map(|race| race.0);
    let capacity = gear::capacity(&r.equipment, registry, r.stats, skills, race);
    let allowed = bag::amount_within_weight_limit(weight, capacity, def.weight, amount);

    let no_room = gear::receive(
        &mut r.inventory,
        &mut r.equipment,
        registry,
        item,
        allowed,
        instance,
    );
    if allowed > no_room
        && gear::is_quick_usable(def)
        && let Some(quick_slots) = r.quick_slots.as_mut()
    {
        quick_slots.auto_assign(item);
    }
    Given {
        no_room,
        too_heavy: amount - allowed,
    }
}

/// Spawns what didn't fit at the character's feet, as a clickable `DroppedItem`. It looks like
/// loot (a bag or its own model, a floating marker: `chests::api::ground_model`), and its `Name`
/// is what the UI shows when the mouse is over it.
fn drop_on_ground(
    commands: &mut Commands,
    registry: &Registry<ItemDef>,
    models: &Registry<ModelDef>,
    at: Vec3,
    dropped: DroppedItem,
) {
    let Some(def) = registry.get(dropped.item) else {
        return;
    };
    let name = if dropped.amount > 1 {
        format!("{} {}", dropped.amount, def.name)
    } else {
        def.name.to_string()
    };
    commands.spawn((
        Name::new(name),
        Model(ground_model(def, models)),
        Transform::from_translation(at),
        Interactable { radius: 1.0 },
        // Cleaned up automatically when the run ends.
        DespawnOnExit(AppState::InRun),
        dropped,
        children![ground_marker()],
    ));
}

/// `ItemGained` (loot, gathering, crafting, merchants...) → into the character's bag.
pub(super) fn receive_items(
    mut commands: Commands,
    mut gained: MessageReader<ItemGained>,
    registry: Res<Registry<ItemDef>>,
    models: Res<Registry<ModelDef>>,
    mut receivers: Query<Receiver>,
    mut refused: MessageWriter<PickupRefused>,
) {
    for msg in gained.read() {
        let Ok(mut r) = receivers.get_mut(msg.entity) else {
            warn!(
                "ItemGained ({} x{}) for {} which has no inventory",
                msg.item, msg.amount, msg.entity
            );
            continue;
        };
        let given = give(
            &mut r,
            &registry,
            msg.item,
            msg.amount,
            msg.instance.clone(),
        );
        let Some(refusal) = given.refusal(msg.entity, msg.item) else {
            continue;
        };
        refused.write(refusal);
        info!(
            "{} couldn't take {} x{} ({} no room, {} too heavy)",
            msg.entity,
            msg.item,
            given.overflow(),
            given.no_room,
            given.too_heavy
        );
        if let Some(transform) = r.transform {
            drop_on_ground(
                &mut commands,
                &registry,
                &models,
                transform.translation,
                DroppedItem {
                    item: msg.item,
                    amount: given.overflow(),
                    instance: msg.instance.clone(),
                },
            );
        }
    }
}

/// Clicking a `DroppedItem` (the player module sends `InteractIntent` once in range) picks up
/// as much of it as fits now.
pub(super) fn pick_up_dropped_items(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    registry: Res<Registry<ItemDef>>,
    mut dropped: Query<(&mut DroppedItem, &Transform, &Interactable)>,
    mut receivers: Query<Receiver>,
    grid: Option<Res<FloorGrid>>,
    mut refused: MessageWriter<PickupRefused>,
) {
    for intent in intents.read() {
        // Other modules (chests, NPCs, stations) read the same intents; only react to ours.
        let Some(target) = intent.target else {
            continue;
        };
        let Ok((mut item, item_transform, interactable)) = dropped.get_mut(target) else {
            continue;
        };
        let Ok(mut r) = receivers.get_mut(intent.actor) else {
            continue;
        };
        // The same reach rule as every other interactable: close, and a short walk leads there
        // (no picking things up through a wall).
        if let Some(actor_transform) = r.transform
            && !within_reach(
                grid.as_deref(),
                actor_transform.translation,
                item_transform.translation,
                interactable.radius,
            )
        {
            continue;
        }
        let given = give(
            &mut r,
            &registry,
            item.item,
            item.amount,
            item.instance.clone(),
        );
        match given.refusal(intent.actor, item.item) {
            None => commands.entity(target).despawn(),
            Some(refusal) => {
                info!(
                    "{} can't carry all of {} right now",
                    intent.actor, item.item
                );
                refused.write(refusal);
                item.amount = given.overflow();
            }
        }
    }
}

/// Weight vs capacity → `CarryLoad` and the `Encumbered` marker (movement reads it).
#[allow(clippy::type_complexity)]
pub(super) fn update_carry_load(
    mut commands: Commands,
    registry: Res<Registry<ItemDef>>,
    mut characters: Query<(
        Entity,
        &Inventory,
        &Equipment,
        &Stats,
        Option<&Skills>,
        Option<&Race>,
        &mut CarryLoad,
        Has<Encumbered>,
    )>,
) {
    let no_skills = Skills::default();
    for (entity, inventory, equipment, stats, skills, race, mut load, encumbered) in &mut characters
    {
        let skills = skills.unwrap_or(&no_skills);
        let new_load = CarryLoad {
            weight: bag::carried_weight(inventory, equipment, &registry),
            capacity: gear::capacity(equipment, &registry, stats, skills, race.map(|r| r.0)),
        };
        load.set_if_neq(new_load);

        // `Has<T>` is a cheap "does this entity have T?" without borrowing it.
        let should_be = new_load.weight > new_load.capacity;
        if should_be && !encumbered {
            info!(
                "{entity} is encumbered ({:.1} / {:.1})",
                new_load.weight, new_load.capacity
            );
            commands.entity(entity).insert(Encumbered);
        } else if !should_be && encumbered {
            info!("{entity} is no longer encumbered");
            commands.entity(entity).remove::<Encumbered>();
        }
    }
}

/// Items left on the ground don't follow you to the next floor.
pub(super) fn clear_dropped_items_on_new_floor(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    dropped: Query<Entity, With<DroppedItem>>,
) {
    // `read().count()` also marks the messages as read, so we don't react twice.
    if floors.read().count() == 0 {
        return;
    }
    for entity in &dropped {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::super::InventoryPlugin;
    use super::*;
    use crate::content::BaseContentPlugin;
    use crate::content::items::{
        BASIC_BACKPACK, HEALING_POTION, IRON_MAIL, STAFF_ITEM, SWORD_ITEM, TRAVELER_GARB,
        WARRIORS_PACK,
    };
    use crate::core::CorePlugin;
    use crate::core::components::Player;
    use crate::core::ids::{ModelId, RaceId};
    use crate::core::stats::{Requirement, Stat, carry_capacity};
    use std::time::Duration;

    /// A headless app in `InRun` with the real content, plus one player.
    fn app_with_player() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin, InventoryPlugin))
            .insert_state(AppState::InRun)
            // Run exactly one fixed tick per `app.update()`, whatever the real time.
            .insert_resource(Time::<Fixed>::from_seconds(0.01))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(10),
            ));
        let player = app
            .world_mut()
            .spawn((
                Player,
                Inventory::default(),
                Equipment::default(),
                Gold::default(),
                Stats::new([10; 5]),
                Skills::default(),
                Transform::default(),
            ))
            .id();
        tick(&mut app);
        (app, player)
    }

    fn tick(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn give_item(app: &mut App, player: Entity, item: ItemId, amount: u32) {
        app.world_mut()
            .write_message(ItemGained::stack(player, item, amount));
        tick(app);
    }

    #[test]
    fn equipping_updates_weapon_and_armor() {
        let (mut app, player) = app_with_player();
        // Unarmed and unarmored to start with.
        assert_eq!(app.world().get::<Weapon>(player).unwrap().0, gear::UNARMED);
        assert_eq!(app.world().get::<Armor>(player).unwrap().0, 0.0);

        give_item(&mut app, player, SWORD_ITEM, 1);
        give_item(&mut app, player, TRAVELER_GARB, 1);
        let world = app.world();
        assert_eq!(world.get::<Weapon>(player).unwrap().0.damage, 10.0);
        assert_eq!(world.get::<Armor>(player).unwrap().0, 1.0);

        // Swap the sword for a staff from the bag.
        give_item(&mut app, player, STAFF_ITEM, 1);
        app.world_mut().write_message(EquipIntent {
            entity: player,
            inventory_slot: 0,
        });
        tick(&mut app);
        let world = app.world();
        assert_eq!(world.get::<Weapon>(player).unwrap().0.damage, 7.0);
        assert_eq!(world.get::<Inventory>(player).unwrap().count(SWORD_ITEM), 1);

        app.world_mut().write_message(UnequipIntent {
            entity: player,
            slot: EquipSlot::Armor,
        });
        tick(&mut app);
        assert_eq!(app.world().get::<Armor>(player).unwrap().0, 0.0);
    }

    #[test]
    fn requirements_follow_stats_continuously() {
        let (mut app, player) = app_with_player();
        // Iron Mail needs 12 Strength; the player has 10.
        give_item(&mut app, player, IRON_MAIL, 1);
        let world = app.world();
        assert!(!world.get::<ActiveGear>(player).unwrap().armor);
        assert_eq!(world.get::<Armor>(player).unwrap().0, 0.0);
        assert_eq!(world.get::<Stats>(player).unwrap().gear, [0.0; 5]);

        // A strength potion kicks in (the effects module writes `Stats::status`).
        app.world_mut().get_mut::<Stats>(player).unwrap().status[Stat::Strength.index()] = 2.0;
        tick(&mut app);
        let world = app.world();
        assert_eq!(world.get::<Armor>(player).unwrap().0, 3.0);
        let stats = world.get::<Stats>(player).unwrap();
        assert_eq!(stats.effective(Stat::Toughness), 15.0);
        assert_eq!(stats.effective(Stat::Agility), 7.0);

        // It wears off.
        app.world_mut().get_mut::<Stats>(player).unwrap().status[Stat::Strength.index()] = 0.0;
        tick(&mut app);
        assert_eq!(app.world().get::<Armor>(player).unwrap().0, 0.0);
        assert_eq!(app.world().get::<Stats>(player).unwrap().gear, [0.0; 5]);
    }

    #[test]
    fn heavy_loads_encumber_and_then_refuse_items() {
        let (mut app, player) = app_with_player();
        let capacity = carry_capacity(10.0, 0.0); // 11 kg with 10 Strength, no backpack.

        // Iron Mail (8 kg) is equipped, a second one goes in the bag: 16 kg > 11.
        give_item(&mut app, player, IRON_MAIL, 2);
        let load = *app.world().get::<CarryLoad>(player).unwrap();
        assert_eq!(load.capacity, capacity);
        assert_eq!(load.weight, 16.0);
        assert!(app.world().get::<Encumbered>(player).is_some());

        // Limit is 16.5 kg: a third mail is refused and dropped at the player's feet.
        app.world_mut()
            .write_message(ItemGained::stack(player, IRON_MAIL, 1));
        app.update();
        let refusals: Vec<PickupRefused> = app
            .world()
            .resource::<Messages<PickupRefused>>()
            .iter_current_update_messages()
            .copied()
            .collect();
        tick(&mut app);
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .unwrap()
                .count(IRON_MAIL),
            1
        );
        let mut dropped = app.world_mut().query::<(Entity, &DroppedItem)>();
        let (drop_entity, item) = dropped.single(app.world()).unwrap();
        assert_eq!(item.item, IRON_MAIL);
        // Bug 6 of the first playtest: the refusal was only a log line. Now it is a fact the UI
        // shows ("Too heavy to carry: Iron Mail"), and the item on the ground has a name and
        // looks like loot (its own model since task 35; a bag only for placeholder models).
        assert!(
            refusals.iter().any(|r| r.entity == player
                && r.item == IRON_MAIL
                && r.amount == 1
                && r.reason == PickupRefusal::TooHeavy),
            "{refusals:?}"
        );
        assert_eq!(
            app.world().get::<Name>(drop_entity).map(Name::as_str),
            Some("Iron Mail")
        );
        assert_eq!(
            app.world().get::<Model>(drop_entity),
            Some(&Model(ModelId(IRON_MAIL.0)))
        );

        // Lighten the load (8 kg): no longer encumbered.
        app.world_mut().write_message(ItemConsumed {
            entity: player,
            item: IRON_MAIL,
        });
        tick(&mut app);
        assert!(app.world().get::<Encumbered>(player).is_none());

        // Now the dropped mail can be picked up again.
        app.world_mut().write_message(InteractIntent {
            actor: player,
            target: Some(drop_entity),
        });
        tick(&mut app);
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .unwrap()
                .count(IRON_MAIL),
            1
        );
        assert!(app.world().get_entity(drop_entity).is_err());
        assert!(app.world().get::<Encumbered>(player).is_some());
    }

    /// The bag slot holding `item`.
    fn slot_of(app: &App, player: Entity, item: ItemId) -> usize {
        let inventory = app.world().get::<Inventory>(player).unwrap();
        inventory
            .slots
            .iter()
            .position(|slot| match slot {
                InventorySlot::Stack { item: i, .. } => *i == item,
                InventorySlot::Unique(instance) => instance.item == item,
            })
            .unwrap()
    }

    #[test]
    fn dropped_items_land_next_to_you_and_anyone_can_pick_them_up() {
        let (mut app, player) = app_with_player();
        give_item(&mut app, player, SWORD_ITEM, 1); // equipped (the weapon slot was empty)
        give_item(&mut app, player, STAFF_ITEM, 1); // into the bag
        give_item(&mut app, player, HEALING_POTION, 3);

        // Drop the whole stack of potions.
        let slot = slot_of(&app, player, HEALING_POTION);
        app.world_mut().write_message(DropIntent {
            entity: player,
            inventory_slot: slot,
        });
        tick(&mut app);
        let inventory = app.world().get::<Inventory>(player).unwrap();
        assert_eq!(inventory.count(HEALING_POTION), 0);
        let mut dropped = app
            .world_mut()
            .query::<(Entity, &DroppedItem, &Transform, &Name)>();
        let (potions, item, transform, name) = dropped.single(app.world()).unwrap();
        assert_eq!((item.item, item.amount), (HEALING_POTION, 3));
        assert_eq!(name.as_str(), "3 Healing Potion");
        // Next to the player (who faces +Z), not under their feet.
        assert!((transform.translation - Vec3::Z * DROP_DISTANCE).length() < 1e-4);

        // Someone else picks them up.
        let friend = app
            .world_mut()
            .spawn((
                Player,
                Inventory::default(),
                Equipment::default(),
                Gold::default(),
                Stats::new([10; 5]),
                Skills::default(),
                Transform::from_xyz(0.5, 0.0, 0.5),
            ))
            .id();
        tick(&mut app);
        app.world_mut().write_message(InteractIntent {
            actor: friend,
            target: Some(potions),
        });
        tick(&mut app);
        assert!(app.world().get_entity(potions).is_err());
        let friends = app.world().get::<Inventory>(friend).unwrap();
        assert_eq!(friends.count(HEALING_POTION), 3);

        // A unique item keeps its own data (here: the staff's inscriptions) on the ground.
        let slot = slot_of(&app, player, STAFF_ITEM);
        let InventorySlot::Unique(staff) =
            app.world().get::<Inventory>(player).unwrap().slots[slot].clone()
        else {
            panic!("the staff is unique");
        };
        app.world_mut().write_message(DropIntent {
            entity: player,
            inventory_slot: slot,
        });
        tick(&mut app);
        let mut dropped = app.world_mut().query::<&DroppedItem>();
        let item = dropped.single(app.world()).unwrap();
        assert_eq!(item.instance.as_ref(), Some(&staff));
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .unwrap()
                .count(STAFF_ITEM),
            0
        );

        // Dropping a slot that doesn't exist does nothing.
        app.world_mut().write_message(DropIntent {
            entity: player,
            inventory_slot: 99,
        });
        tick(&mut app);
    }

    #[test]
    fn only_active_backpacks_add_capacity() {
        let (mut app, player) = app_with_player();
        let base = carry_capacity(10.0, 0.0);
        give_item(&mut app, player, BASIC_BACKPACK, 1);
        assert_eq!(
            app.world().get::<CarryLoad>(player).unwrap().capacity,
            base + 10.0
        );

        // Warrior's Pack needs 30 Strength: equipped, but it adds nothing.
        give_item(&mut app, player, WARRIORS_PACK, 1);
        app.world_mut().write_message(EquipIntent {
            entity: player,
            inventory_slot: 0,
        });
        tick(&mut app);
        let world = app.world();
        assert!(!world.get::<ActiveGear>(player).unwrap().backpack);
        assert_eq!(world.get::<CarryLoad>(player).unwrap().capacity, base);
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .count(BASIC_BACKPACK),
            1
        );
    }

    #[test]
    fn race_component_decides_racial_items() {
        // No base item has a race requirement yet, so add one to the real registry.
        let (mut app, player) = app_with_player();
        let garb = app
            .world()
            .resource::<Registry<ItemDef>>()
            .get(TRAVELER_GARB)
            .unwrap()
            .clone();
        app.world_mut()
            .resource_mut::<Registry<ItemDef>>()
            .register(ItemDef {
                id: ItemId("test_elven_mail"),
                requirements: &[Requirement::Race(RaceId("elf"))],
                ..garb
            });
        give_item(&mut app, player, ItemId("test_elven_mail"), 1);
        // The test player has no `Race`: the item is equipped but inactive.
        assert!(!app.world().get::<ActiveGear>(player).unwrap().armor);

        app.world_mut()
            .entity_mut(player)
            .insert(Race(RaceId("elf")));
        tick(&mut app);
        assert!(app.world().get::<ActiveGear>(player).unwrap().armor);
        assert_eq!(app.world().get::<Armor>(player).unwrap().0, 1.0);

        app.world_mut()
            .entity_mut(player)
            .insert(Race(RaceId("human")));
        tick(&mut app);
        assert!(!app.world().get::<ActiveGear>(player).unwrap().armor);
    }

    #[test]
    fn consumed_items_and_gold() {
        let (mut app, player) = app_with_player();
        give_item(&mut app, player, HEALING_POTION, 3);
        assert_eq!(
            app.world().get::<QuickSlots>(player).unwrap().get(0),
            Some(HEALING_POTION)
        );

        app.world_mut().write_message(ItemConsumed {
            entity: player,
            item: HEALING_POTION,
        });
        app.world_mut().write_message(GoldGained {
            entity: player,
            amount: 42,
        });
        tick(&mut app);
        let world = app.world();
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .count(HEALING_POTION),
            2
        );
        assert_eq!(world.get::<Gold>(player).unwrap().0, 42);
    }

    #[test]
    fn equipping_works_while_a_window_freezes_the_game() {
        use crate::core::components::ModalWindow;
        use crate::core::states::PauseState;
        use crate::inventory::api::EquipIntent;

        let (mut app, player) = app_with_player();
        app.world_mut().spawn(ModalWindow);
        tick(&mut app);
        assert_eq!(
            *app.world().resource::<State<PauseState>>().get(),
            PauseState::Frozen
        );

        give_item(&mut app, player, ItemId("iron_mail"), 1);
        // Gear goes straight into an empty slot; take it off and put it back on via intents.
        app.world_mut()
            .write_message(crate::inventory::api::UnequipIntent {
                entity: player,
                slot: EquipSlot::Armor,
            });
        tick(&mut app);
        assert!(
            app.world()
                .get::<Equipment>(player)
                .unwrap()
                .armor
                .is_none()
        );
        app.world_mut().write_message(EquipIntent {
            entity: player,
            inventory_slot: 0,
        });
        tick(&mut app);
        assert!(
            app.world()
                .get::<Equipment>(player)
                .unwrap()
                .armor
                .is_some()
        );
    }

    #[test]
    fn quick_slots_can_be_rebound() {
        let (mut app, player) = app_with_player();
        give_item(&mut app, player, HEALING_POTION, 1);
        app.world_mut().write_message(AssignQuickSlotIntent {
            entity: player,
            quick_slot: 3,
            item: Some(HEALING_POTION),
        });
        tick(&mut app);
        let slots = app.world().get::<QuickSlots>(player).unwrap();
        assert_eq!(slots.0, [None, None, None, Some(HEALING_POTION)]);
    }
}
