//! Key rules: which key opens what, and using one up. Pure functions over the shared
//! `Inventory` data.
//!
//! Keys are recognised by their `ItemKind::Key(kind)`, not by item ID, so a DLC key item works
//! as soon as it is registered.
//!
//! | Key        | Opens                                   | Used up? |
//! |------------|-----------------------------------------|----------|
//! | Tower Key  | the stairs on floor 0                   | no (it's the key to the tower) |
//! | Iron Key   | one locked door, on the floor where it was found (`bound_floor`) | yes |
//! | Gold Key   | any locked chest                        | yes      |

use crate::core::ids::ItemId;
use crate::core::items::{Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind, KeyKind};
use crate::core::registry::Registry;

/// The kind of key `item` is, if it is one.
pub fn key_kind(items: &Registry<ItemDef>, item: ItemId) -> Option<KeyKind> {
    match items.get(item)?.kind {
        ItemKind::Key(kind) => Some(kind),
        _ => None,
    }
}

/// The item to give for a key of `kind` (the first one registered).
pub fn key_item(items: &Registry<ItemDef>, kind: KeyKind) -> Option<ItemId> {
    items
        .iter()
        .find(|def| matches!(def.kind, ItemKind::Key(k) if k == kind))
        .map(|def| def.id)
}

/// The instance a key found on floor `depth` is given: Iron Keys are bound to their floor;
/// other keys are plain stackable items (`None`).
pub fn found_key_instance(kind: KeyKind, item: ItemId, depth: u32) -> Option<ItemInstance> {
    (kind == KeyKind::Iron).then(|| ItemInstance {
        bound_floor: Some(depth),
        ..ItemInstance::new(item)
    })
}

/// Whether a key bound to `bound_floor` works on floor `depth`. Only Iron Keys care. A key
/// with no floor (never found on one, e.g. handed out by a dev tool) works anywhere.
pub fn works_here(kind: KeyKind, bound_floor: Option<u32>, depth: u32) -> bool {
    kind != KeyKind::Iron || bound_floor.is_none_or(|floor| floor == depth)
}

/// The bag slot of a key of `kind` that works on floor `depth`. Prefers the last slot, like
/// the inventory takes items from the bottom of the bag.
pub fn find_key(
    inventory: &Inventory,
    items: &Registry<ItemDef>,
    kind: KeyKind,
    depth: u32,
) -> Option<usize> {
    inventory.slots.iter().rposition(|slot| {
        let (item, bound_floor) = match slot {
            InventorySlot::Stack { item, amount } if *amount > 0 => (*item, None),
            InventorySlot::Unique(instance) => (instance.item, instance.bound_floor),
            InventorySlot::Stack { .. } => return false,
        };
        key_kind(items, item) == Some(kind) && works_here(kind, bound_floor, depth)
    })
}

pub fn has_key(
    inventory: &Inventory,
    items: &Registry<ItemDef>,
    kind: KeyKind,
    depth: u32,
) -> bool {
    find_key(inventory, items, kind, depth).is_some()
}

/// Uses up one key of `kind` that works on floor `depth`. Returns false (and changes nothing)
/// if there is none.
///
/// This edits the shared `Inventory` directly instead of sending `ItemConsumed`, for two reasons:
/// - an Iron Key must be *that floor's* key, and `ItemConsumed` can only say "an Iron Key";
/// - the key must be gone at once, so two locks clicked in the same tick can't both use it
///   (the inventory module applies `ItemConsumed` later, in `Update`).
pub fn use_key(
    inventory: &mut Inventory,
    items: &Registry<ItemDef>,
    kind: KeyKind,
    depth: u32,
) -> bool {
    let Some(index) = find_key(inventory, items, kind, depth) else {
        return false;
    };
    match &mut inventory.slots[index] {
        InventorySlot::Stack { amount, .. } if *amount > 1 => *amount -= 1,
        _ => {
            inventory.slots.remove(index);
        }
    }
    true
}
