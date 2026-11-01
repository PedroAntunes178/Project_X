//! Status effects. Owned by: effects (task 17).

use bevy::prelude::*;

use crate::core::ids::StatusId;
use crate::core::registry::RegisterContent;
use crate::core::status::{StatusBehavior, StatusDef};

pub const FROZEN: StatusId = StatusId("frozen");
pub const BURNING: StatusId = StatusId("burning");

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
    });
}
