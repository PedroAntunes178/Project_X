//! NPCs and dialogue: the floor-0 greeter (tutorial or preset kit), and the city merchant,
//! healer, rune teacher and tavern keeper.
//!
//! ## How it fits together
//!
//! ```text
//! world_gen ── FloorGenerated ──> spawn_npcs ──> one NPC per SpawnKind::Npc(name)
//!
//! player ── InteractIntent ──> start_conversations ──> Conversation on the player
//!                                                      (+ DialogueStarted)
//! dialogue box ── DialogueChoiceIntent ──> answer_choices ─┬─> greeter: ItemGained (weapon, rune,
//!                                                          │   starter items, Tower Key),
//!                                                          │   GoldGained, RunState.weapon,
//!                                                          │   Tutorial + herbs by the cauldron
//!                                                          ├─> healer: Health up, Gold down
//!                                                          ├─> Trade: merchants OpenShopRequested
//!                                                          └─> rune teacher: runes SafeReadRequested
//!                                                              / RemoveCurseRequested
//! runes ── RuneRead / CurseRemoved / RunesRefused ──> rune_teacher_replies (the NPC's reply)
//! ItemGained, Crafted, RuneRead, Inscribed, EntityDied ──> track_lessons (tutorial checklist)
//! ```
//!
//! - [`api`]: what other modules see (the `Npc` component, intents, facts, formulas).
//! - [`rules`]: pure rules (healer prices, tavern hints, what the greeter hands out).
//! - [`dialogue`]: the dialogue trees as data, and turning a node into what the box shows.
//! - [`talk`]: conversations (start, answer, act, end).
//! - [`tutorial`]: the greeter's lessons and the herbs it leaves.
//! - [`spawn`]: the NPC entities and their looks.
//! - [`window`]: the dialogue box.
//!
//! ## Clocks
//! Talking takes no gameplay time, so everything here is bookkeeping in `Update` (it works
//! while the dialogue box freezes single-player). The healer changes `Health` directly, which
//! is fine at any time; items and gold go through `ItemGained`/`GoldGained` like everyone's.

pub mod api;
pub mod dialogue;
pub mod rules;
pub mod spawn;
pub mod talk;
pub mod tutorial;
pub mod window;

#[cfg(test)]
mod tests;

use bevy::prelude::*;

use api::NpcsSystems;

use crate::core::states::AppState;
use crate::runes::api::RunesSystems;

pub use spawn::{NPC_REACH, npc_bundle};
pub use talk::{Conversation, Reply};
pub use tutorial::{Lesson, Tutorial, TutorialHerb};
pub use window::{AnswerButton, DialogueWindow};

/// Marks every entity this module spawns for a floor (NPCs, tutorial herbs), so the old floor's
/// ones can be removed when a new floor is generated.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct NpcsFloorEntity;

pub struct NpcsPlugin;

impl Plugin for NpcsPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // Messages of other modules we send or read.
        crate::merchants::api::register(app);
        crate::runes::api::register(app);
        crate::crafting::api::register(app);
        crate::chests::api::register(app);
        spawn::register_models(app);

        app.configure_sets(Update, NpcsSystems.run_if(in_state(AppState::InRun)))
            .add_systems(
                Update,
                (
                    spawn::spawn_npcs,
                    talk::start_conversations,
                    // Our requests to the runes module are handled in the same frame.
                    talk::answer_choices.before(RunesSystems),
                    tutorial::track_lessons,
                    talk::rune_teacher_replies.after(RunesSystems),
                    talk::end_stale_conversations,
                    window::sync_windows,
                    tutorial::show_tracker,
                )
                    .chain()
                    .in_set(NpcsSystems),
            )
            .add_systems(Update, window::hover_answers)
            .add_observer(window::on_answer)
            .add_observer(window::on_window_removed)
            .add_observer(talk::on_conversation_removed);
    }
}
