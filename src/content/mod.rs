//! The base game's content pack: every weapon, item, monster, biome... is a definition
//! registered here. A DLC would be another folder like this one with its own plugin.
//!
//! Each file is owned by the task that implements that kind of content (see `CLAUDE.md`).
//! Phase 0 only adds the minimum M1 placeholders so everything compiles and validates.
//!
//! Every file also registers the placeholder models (`ModelDef`) for its content.

pub mod abilities;
pub mod appearances;
pub mod arenas;
pub mod biomes;
pub mod characters;
pub mod food;
pub mod gatherables;
pub mod items;
pub mod loot;
pub mod monsters;
pub mod races;
pub mod skills;
pub mod sounds;
pub mod stations;
pub mod statuses;
pub mod structures;

use bevy::prelude::*;

pub struct BaseContentPlugin;

impl Plugin for BaseContentPlugin {
    fn build(&self, app: &mut App) {
        sounds::register(app);
        skills::register(app);
        abilities::register(app);
        statuses::register(app);
        items::register(app);
        food::register(app);
        loot::register(app);
        monsters::register(app);
        gatherables::register(app);
        arenas::register(app);
        biomes::register(app);
        races::register(app);
        characters::register(app);
        appearances::register(app);
        stations::register(app);
        structures::register(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::CorePlugin;
    use crate::core::validation::validate_content;

    #[test]
    fn base_content_is_valid() {
        let mut app = App::new();
        app.add_plugins((
            bevy::state::app::StatesPlugin,
            CorePlugin,
            BaseContentPlugin,
        ));
        let errors = validate_content(app.world());
        assert!(errors.is_empty(), "content errors:\n{}", errors.join("\n"));
    }
}
