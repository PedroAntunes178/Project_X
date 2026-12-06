//! Conversations: starting one on `InteractIntent`, answering `DialogueChoiceIntent`s (and
//! carrying out their actions), and ending them.
//!
//! A conversation is a [`Conversation`] component on the *player* (the state), shown by a
//! dialogue window (the view, see `window.rs`). Keeping the state on the player means the
//! gameplay side doesn't depend on the UI: tests run conversations without any window.
//!
//! Everything here is bookkeeping, so it runs in `Update` and keeps working while the dialogue
//! window freezes the game.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::api::{
    DialogueAction, DialogueChoiceIntent, DialogueEnded, DialogueStarted, Healed, KitReceived,
    Next, Npc, heal_quote,
};
use super::dialogue::{Ctx, DialogueTree, DialogueView, tree_for, view};
use super::rules::{STARTER_GOLD, STARTER_ITEMS, TUTORIAL_BONUS_GOLD, tutorial_rune};
use super::tutorial::{Tutorial, leave_herbs};
use crate::content::items::TOWER_KEY;
use crate::core::abilities::{AbilityDef, Inscription};
use crate::core::components::{Dead, FloorPos, Health, Interactable, ModalWindow, Player};
use crate::core::grid::{FloorGrid, POINT_SPACING};
use crate::core::ids::ItemId;
use crate::core::items::{Equipment, Gold, Inventory, ItemDef, ItemInstance};
use crate::core::messages::{GoldGained, InteractIntent, ItemGained, Teleported};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::crafting::api::RecipeDef;
use crate::merchants::api::OpenShopRequested;
use crate::runes::api::{
    CurseRemoved, RemoveCurseRequested, RuneRead, RuneSlot, RunesRefused, SafeReadRequested,
    curse_removal_fee, inscription_at, safe_reading_fee,
};

/// Extra distance (meters) accepted on top of an NPC's `Interactable::radius`: the player module
/// sends the intent up to one point spacing further away when its walk ends short.
pub const REACH_SLACK: f32 = POINT_SPACING + 0.25;

/// How far (meters) beyond its reach a player may drift from the NPC (co-op: the game keeps
/// running while you talk) before the conversation ends by itself.
pub const LEAVE_DISTANCE: f32 = 4.0;

/// A player's ongoing conversation. Lives on the player entity; removing it ends the
/// conversation (and closes the window, see `on_conversation_removed`).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Conversation {
    pub npc: Entity,
    /// The NPC's dialogue tree.
    pub tree: &'static DialogueTree,
    /// The node being shown.
    pub node: &'static str,
    /// The NPC's answer to the last action ("Not enough gold", "You learned Power Strike!"),
    /// shown under the line. `good` picks the color.
    pub reply: Option<Reply>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub text: String,
    pub good: bool,
}

impl Reply {
    fn good(text: impl Into<String>) -> Option<Self> {
        Some(Self {
            text: text.into(),
            good: true,
        })
    }

    fn bad(text: impl Into<String>) -> Option<Self> {
        Some(Self {
            text: text.into(),
            good: false,
        })
    }
}

// ------------------------------------------------------------------------------ reading state

/// Everything needed to build a dialogue [`Ctx`] for a player: a *system parameter* bundle.
/// `#[derive(SystemParam)]` lets a system take this one struct instead of ten parameters, and
/// Bevy fills in each field like a normal system parameter.
#[derive(SystemParam)]
pub struct DialogueState<'w, 's> {
    run: Option<Res<'w, RunState>>,
    grid: Option<Res<'w, FloorGrid>>,
    items: Res<'w, Registry<ItemDef>>,
    abilities: Res<'w, Registry<AbilityDef>>,
    monsters: Option<Res<'w, Registry<MonsterDef>>>,
    #[allow(clippy::type_complexity)]
    players: Query<
        'w,
        's,
        (
            Option<&'static Health>,
            Option<&'static Gold>,
            Option<&'static Inventory>,
            Option<&'static Equipment>,
            Option<&'static Tutorial>,
        ),
        With<Player>,
    >,
}

impl DialogueState<'_, '_> {
    /// The current floor: the run's depth, or the grid's when there is no run (demos, tests).
    fn depth(&self) -> u32 {
        self.run
            .as_ref()
            .map(|r| r.depth)
            .or_else(|| self.grid.as_ref().map(|g| g.depth))
            .unwrap_or(0)
    }

    /// A snapshot of `player` for the dialogue rules. `None` if it isn't a player.
    pub fn ctx(&self, player: Entity) -> Option<Ctx<'_>> {
        let (health, gold, inventory, equipment, tutorial) = self.players.get(player).ok()?;
        Some(Ctx {
            depth: self.depth(),
            run: self.run.as_deref(),
            tutorial,
            health,
            gold: gold.map_or(0, |g| g.0),
            inventory,
            equipment,
            items: &self.items,
            abilities: &self.abilities,
            monsters: self.monsters.as_deref(),
        })
    }

    /// What `conversation` shows to `player` right now.
    pub fn view(&self, player: Entity, conversation: &Conversation) -> Option<DialogueView> {
        let ctx = self.ctx(player)?;
        let node = conversation.tree.node(conversation.node)?;
        Some(view(node, &ctx))
    }
}

// ------------------------------------------------------------------------------ starting

/// Whether a player at `actor` is close enough to talk to an NPC at `npc` with reach `radius`.
/// Only the horizontal distance counts.
pub fn in_reach(actor: Vec3, npc: Vec3, radius: f32) -> bool {
    actor.xz().distance(npc.xz()) <= radius + REACH_SLACK
}

/// `InteractIntent` on an NPC (or, with no target, the nearest NPC in reach) starts a
/// conversation: a [`Conversation`] on the player at the tree's entry node. Ignored while the
/// player is already talking or another window is open.
#[allow(clippy::type_complexity)]
pub(super) fn start_conversations(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    npcs: Query<(Entity, &Npc, &Transform, &Interactable)>,
    players: Query<(&Transform, Has<Conversation>), (With<Player>, Without<Dead>)>,
    windows: Query<(), With<ModalWindow>>,
    state: DialogueState,
    mut started: MessageWriter<DialogueStarted>,
) {
    let mut busy = !windows.is_empty();
    for intent in intents.read() {
        let Ok((player, talking)) = players.get(intent.actor) else {
            continue; // only living players talk
        };
        let at = player.translation;
        let reach = |(_, _, t, i): &(Entity, &Npc, &Transform, &Interactable)| {
            in_reach(at, t.translation, i.radius)
        };
        let npc = match intent.target {
            Some(target) => npcs.get(target).ok().filter(reach),
            // "Interact with what's nearest": the closest NPC in reach, if any.
            None => npcs.iter().filter(reach).min_by(|a, b| {
                let da = a.2.translation.distance_squared(at);
                let db = b.2.translation.distance_squared(at);
                da.total_cmp(&db)
            }),
        };
        let Some((npc, Npc(name), ..)) = npc else {
            continue; // not about an NPC (another module handles it), or out of reach
        };
        if talking || busy {
            continue;
        }
        let Some(tree) = tree_for(name) else {
            warn!("NPC {name} has no dialogue tree");
            continue;
        };
        let Some(ctx) = state.ctx(intent.actor) else {
            continue;
        };
        let node = tree.entry(&ctx);
        commands.entity(intent.actor).insert(Conversation {
            npc,
            tree,
            node,
            reply: None,
        });
        started.write(DialogueStarted {
            player: intent.actor,
            npc,
        });
        // One window at a time.
        busy = true;
    }
}

// ------------------------------------------------------------------------------ answering

/// The message writers the dialogue actions use, bundled so `answer_choices` stays readable.
#[derive(SystemParam)]
pub struct ActionWriters<'w> {
    items: MessageWriter<'w, ItemGained>,
    gold: MessageWriter<'w, GoldGained>,
    shop: MessageWriter<'w, OpenShopRequested>,
    safe_read: MessageWriter<'w, SafeReadRequested>,
    remove_curse: MessageWriter<'w, RemoveCurseRequested>,
    healed: MessageWriter<'w, Healed>,
    kit: MessageWriter<'w, KitReceived>,
    teleported: MessageWriter<'w, Teleported>,
}

/// Something an action changes on the player, applied after the read-only checks (the
/// dialogue state reads `Health` and `Gold`, so they can't be borrowed mutably at the same
/// time; a `ParamSet` gives us one at a time). `RunState` too: the dialogue state reads it.
enum Change {
    Heal {
        amount: f32,
        fee: u32,
    },
    /// The run's weapon (`RunState::weapon`).
    SetWeapon(ItemId),
    StartTutorial(ItemId),
    EndTutorial,
}

/// Answers `DialogueChoiceIntent`s: checks the option is on offer right now (a stale button
/// from a moment ago does nothing), performs its action and moves the conversation on.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn answer_choices(
    mut commands: Commands,
    mut intents: MessageReader<DialogueChoiceIntent>,
    mut conversations: Query<&mut Conversation>,
    mut sets: ParamSet<(
        DialogueState,
        Query<(&mut Health, &mut Gold), With<Player>>,
        Option<ResMut<RunState>>,
    )>,
    npc_points: Query<&FloorPos, With<Npc>>,
    recipes: Option<Res<Registry<RecipeDef>>>,
    mut out: ActionWriters,
) {
    for intent in intents.read() {
        let player = intent.player;
        let Ok(mut conversation) = conversations.get_mut(player) else {
            continue;
        };

        // First the checks and the messages, with read-only access to the player...
        let (reply, changes) = {
            let state = sets.p0();
            let Some(ctx) = state.ctx(player) else {
                continue;
            };
            let offered = state
                .view(player, &conversation)
                .is_some_and(|v| v.offers(intent.option));
            if !offered {
                debug!("{player} picked an option that isn't on offer: {intent:?}");
                continue;
            }
            perform(player, intent.option.action, &ctx, &mut out)
        };

        // ...then the changes that need mutable access.
        for change in changes {
            match change {
                Change::Heal { amount, fee } => {
                    if let Ok((mut health, mut gold)) = sets.p1().get_mut(player) {
                        // Charge only when the healing happens, never heal past the maximum.
                        gold.0 = gold.0.saturating_sub(fee);
                        health.current = (health.current + amount).min(health.max);
                        out.healed.write(Healed {
                            patient: player,
                            amount,
                            fee,
                        });
                    }
                }
                Change::SetWeapon(weapon) => {
                    if let Some(mut run) = sets.p2() {
                        run.weapon = Some(weapon);
                    }
                }
                Change::StartTutorial(weapon) => {
                    commands.entity(player).insert(Tutorial::new(weapon));
                    let state = sets.p0();
                    if let Some(grid) = state.grid.as_deref() {
                        let near = npc_points.get(conversation.npc).ok().map(|p| p.0);
                        leave_herbs(
                            &mut commands,
                            grid,
                            near,
                            recipes.as_deref(),
                            &state.items,
                            &mut out.teleported,
                        );
                    }
                }
                Change::EndTutorial => {
                    commands.entity(player).remove::<Tutorial>();
                }
            }
        }

        match intent.option.next {
            Next::Node(node) => {
                conversation.node = node;
                conversation.reply = reply;
            }
            Next::End => {
                commands.entity(player).remove::<Conversation>();
            }
        }
    }
}

/// Carries out the message side of `action` for `player` and says what still has to change on
/// the player (applied by the caller, which owns the mutable queries) and what the NPC replies.
fn perform(
    player: Entity,
    action: DialogueAction,
    ctx: &Ctx,
    out: &mut ActionWriters,
) -> (Option<Reply>, Vec<Change>) {
    let mut reply = None;
    let mut changes = Vec::new();
    match action {
        DialogueAction::None => {}
        DialogueAction::TakeKit(weapon) => {
            if give_weapon(player, weapon, ctx, out) {
                give_starter_kit(player, 0, out);
                changes.push(Change::SetWeapon(weapon));
                out.kit.write(KitReceived::Weapon {
                    player,
                    weapon,
                    tutorial: false,
                });
                out.kit.write(KitReceived::TowerKey { player });
            }
        }
        DialogueAction::StartTutorial(weapon) => {
            if give_weapon(player, weapon, ctx, out) {
                if let Some(weapon_def) = ctx.items.get(weapon)
                    && let Some(rune) = tutorial_rune(weapon_def, ctx.items, ctx.abilities)
                {
                    out.items.write(ItemGained::stack(player, rune, 1));
                }
                changes.push(Change::SetWeapon(weapon));
                out.kit.write(KitReceived::Weapon {
                    player,
                    weapon,
                    tutorial: true,
                });
                changes.push(Change::StartTutorial(weapon));
            }
        }
        DialogueAction::FinishTutorial => {
            give_starter_kit(player, TUTORIAL_BONUS_GOLD, out);
            out.kit.write(KitReceived::TowerKey { player });
            changes.push(Change::EndTutorial);
        }
        DialogueAction::SkipTutorial => {
            give_starter_kit(player, 0, out);
            out.kit.write(KitReceived::TowerKey { player });
            changes.push(Change::EndTutorial);
        }
        DialogueAction::Heal => {
            let quote = ctx
                .health
                .and_then(|h| heal_quote(h.current, h.max, ctx.gold, ctx.depth));
            match quote {
                Some(q) => {
                    changes.push(Change::Heal {
                        amount: q.amount,
                        fee: q.fee,
                    });
                    reply = Reply::good(format!(
                        "There. That's {} gold. Try not to bleed on my floor.",
                        q.fee
                    ));
                }
                None if ctx.is_hurt() => {
                    reply = Reply::bad("My herbs cost gold, and you have none to spare.");
                }
                None => reply = Reply::good("Nothing to heal. Off you go."),
            }
        }
        DialogueAction::Trade(shop) => {
            out.shop.write(OpenShopRequested {
                customer: player,
                shop,
            });
        }
        DialogueAction::SafeRead(rune) => {
            // The runes module checks the rest (carried, unread, enough gold) and takes the
            // fee only if the reading happens; its answer comes back as the reply.
            let tier = ctx.items.get(rune).map_or(1, |def| def.tier);
            out.safe_read.write(SafeReadRequested {
                reader: player,
                rune,
                fee: safe_reading_fee(tier, ctx.depth),
            });
        }
        DialogueAction::RemoveCurse { item, kind, index } => {
            let slot = RuneSlot::new(item, kind, index);
            let tier = ctx
                .equipment
                .and_then(|e| inscription_at(e, slot))
                .and_then(|i| match i {
                    Inscription::Cursed(curse) => Some(curse),
                    _ => None,
                })
                .and_then(|curse| ctx.abilities.get(curse))
                .map_or(1, |def| def.tier);
            out.remove_curse.write(RemoveCurseRequested {
                entity: player,
                slot,
                fee: curse_removal_fee(tier, ctx.depth),
            });
        }
    }

    (reply, changes)
}

/// Gives `player` the run's weapon (into the empty weapon slot: the inventory module equips
/// it). Refused (with a log line) if the item isn't a known weapon.
fn give_weapon(player: Entity, weapon: ItemId, ctx: &Ctx, out: &mut ActionWriters) -> bool {
    let Some(def) = ctx.items.get(weapon) else {
        error!("the greeter offers {weapon}, which isn't a registered item");
        return false;
    };
    out.items.write(ItemGained {
        entity: player,
        item: weapon,
        amount: 1,
        instance: Some(ItemInstance::from_def(def)),
    });
    true
}

/// The starter items, gold (plus `bonus_gold`) and the Tower Key.
fn give_starter_kit(player: Entity, bonus_gold: u32, out: &mut ActionWriters) {
    for &(item, amount) in STARTER_ITEMS {
        out.items.write(ItemGained::stack(player, item, amount));
    }
    out.gold.write(GoldGained {
        entity: player,
        amount: STARTER_GOLD + bonus_gold,
    });
    // Keys are unique items: they travel with an instance.
    out.items.write(ItemGained {
        entity: player,
        item: TOWER_KEY,
        amount: 1,
        instance: Some(ItemInstance::new(TOWER_KEY)),
    });
}

// ------------------------------------------------------------------------------ results

/// The rune teacher's answers come back from the runes module (it did the reading or lifted
/// the curse, or refused): show them as the NPC's reply. Runs after the runes module.
pub(super) fn rune_teacher_replies(
    mut conversations: Query<&mut Conversation>,
    mut read: MessageReader<RuneRead>,
    mut removed: MessageReader<CurseRemoved>,
    mut refused: MessageReader<RunesRefused>,
    abilities: Res<Registry<AbilityDef>>,
) {
    let name = |id| {
        abilities
            .get(id)
            .map_or("something", |d: &AbilityDef| d.name)
    };
    let mut replies: Vec<(Entity, Option<Reply>)> = Vec::new();
    for r in read.read().filter(|r| r.safe) {
        replies.push((
            r.reader,
            Reply::good(format!(
                "There. The rune teaches {}, and now so do you.",
                name(r.ability)
            )),
        ));
    }
    for r in removed.read() {
        replies.push((
            r.entity,
            Reply::good(format!("Done: the {} is gone.", name(r.curse))),
        ));
    }
    for r in refused.read() {
        replies.push((r.actor, Reply::bad(r.reason.text())));
    }
    for (player, reply) in replies {
        if let Ok(mut conversation) = conversations.get_mut(player)
            && conversation.tree.npc == crate::core::grid::npc::RUNE_TEACHER
        {
            conversation.reply = reply;
        }
    }
}

// ------------------------------------------------------------------------------ ending

/// Ends conversations that can't go on: the NPC is gone (new floor), the player died or walked
/// away. The game is frozen while the dialogue box is open, so this mostly catches a floor change.
#[allow(clippy::type_complexity)]
pub(super) fn end_stale_conversations(
    mut commands: Commands,
    conversations: Query<(Entity, &Conversation, &Transform, Has<Dead>)>,
    npcs: Query<(&Transform, &Interactable), With<Npc>>,
) {
    for (player, conversation, transform, dead) in &conversations {
        let stays = npcs.get(conversation.npc).is_ok_and(|(npc, interactable)| {
            in_reach(
                transform.translation,
                npc.translation,
                interactable.radius + LEAVE_DISTANCE,
            )
        });
        if dead || !stays {
            commands.entity(player).remove::<Conversation>();
        }
    }
}

/// Observer: a [`Conversation`] was removed (any reason): announce it. The window follows on
/// its own (`window.rs` closes windows whose player stopped talking).
///
/// Observers run immediately when their trigger happens (here: the component's removal), while
/// the removed component can still be read.
pub(super) fn on_conversation_removed(
    removed: On<Remove<Conversation>>,
    conversations: Query<&Conversation>,
    mut ended: MessageWriter<DialogueEnded>,
) {
    if let Ok(conversation) = conversations.get(removed.entity) {
        ended.write(DialogueEnded {
            player: removed.entity,
            npc: conversation.npc,
        });
    }
}
