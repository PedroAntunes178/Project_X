//! Races (body types). Owned by: player (task 1). M1 has only humans.

use bevy::prelude::*;

use crate::core::ids::RaceId;
use crate::core::races::RaceDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

pub const HUMAN: RaceId = RaceId("human");

pub fn register(app: &mut App) {
    app.register_content(RaceDef {
        id: HUMAN,
        name: "Human",
        rig: RigTemplate::Skinned,
    });
}
