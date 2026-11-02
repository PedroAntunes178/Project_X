//! Status effects. Owned by: effects (task 17).

use bevy::prelude::*;

use crate::core::ids::StatusId;
use crate::core::registry::RegisterContent;
use crate::core::status::{StatusBehavior, StatusDef};

pub const FROZEN: StatusId = StatusId("frozen");
pub const BURNING: StatusId = StatusId("burning");
pub const POISON: StatusId = StatusId("poison");
/// From coating a weapon with poison: the next hits poison the target.
pub const POISONED_BLADE: StatusId = StatusId("poisoned_blade");

pub fn register(app: &mut App) {
    app.register_content(StatusDef {
        id: FROZEN,
        name: "Frozen",
        behavior: StatusBehavior::Immobilized,
        beneficial: false,
    })
    .register_content(StatusDef {
        id: BURNING,
        name: "Burning",
        behavior: StatusBehavior::DamageOverTime,
        beneficial: false,
    })
    .register_content(StatusDef {
        id: POISON,
        name: "Poison",
        behavior: StatusBehavior::DamageOverTime,
        beneficial: false,
    })
    .register_content(StatusDef {
        id: POISONED_BLADE,
        name: "Poisoned Blade",
        behavior: StatusBehavior::OnHitApply {
            status: POISON,
            seconds: 4.0,
            potency: 2.0,
        },
        beneficial: true,
    });
}
