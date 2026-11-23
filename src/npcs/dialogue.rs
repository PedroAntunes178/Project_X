//! Dialogue trees as data, and turning a tree node into what the dialogue box shows.
//!
//! ## The data
//! Each NPC has one [`DialogueTree`]: a list of [`DialogueNode`]s, each with a [`Line`] (what the
//! NPC says) and a list of [`Choices`] (the player's answers). An answer has a [`Label`], a
//! [`Condition`] for when it is offered, and a [`DialogueOption`]: an action to perform
//! (`DialogueAction`) and where to go next (`Next`). The tree's `entries` pick the first node
//! when the conversation starts (e.g. the greeter skips the welcome once you hold the key).
//!
//! Some text depends on the game (the tutorial checklist, the healer's price, the tavern's
//! rumours): [`Line::Dynamic`] and [`Label::HealOffer`] name what to compute, and some answers
//! are lists built from the player's things ([`Choices::UnreadRunes`], [`Choices::Curses`]).
//!
//! ## Showing a node
//! [`view`] turns a node into a [`DialogueView`] (plain strings and options) from a [`Ctx`] (a
//! read-only snapshot of the player and the run). It's a pure function, so the window, the
//! choice handler (which checks an option is really on offer) and the tests all agree.

use super::api::{DialogueAction, DialogueOption, Next, boss_hint, heal_quote};
use crate::content::items::{STAFF_ITEM, SWORD_ITEM};
use crate::core::abilities::{AbilityDef, AbilityKind, Inscription};
use crate::core::components::Health;
use crate::core::equipment::EquipSlot;
use crate::core::grid::npc;
use crate::core::items::{Equipment, Inventory, InventorySlot, ItemDef, ItemKind, KeyKind};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::runes::api::{RuneSlot, curse_removal_fee, inscription_at, safe_reading_fee};
use crate::ui::api::item_display_name;

use super::tutorial::Tutorial;

// ------------------------------------------------------------------------------ data types

/// When an answer is offered (or, in `DialogueTree::entries`, where a conversation starts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Always,
    /// The player carries the Tower Key.
    HasTowerKey,
    /// The player is doing the tutorial.
    InTutorial,
    /// The player is doing the tutorial and every lesson is done.
    TutorialComplete,
    /// The player is doing the tutorial and some lesson is left.
    TutorialIncomplete,
    /// The player is missing some health.
    Hurt,
}

/// Text that depends on the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dynamic {
    /// The greeter's checklist of lessons.
    TutorialChecklist,
    /// The tavern keeper's rumours about the bosses below.
    BossHint,
    /// The healer looks you over.
    HealerGreeting,
    /// The rune teacher, before listing your unread runes.
    ReadIntro,
    /// The rune teacher, before listing your cursed slots.
    CurseIntro,
}

/// What the NPC says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Say(&'static str),
    Dynamic(Dynamic),
}

/// The text on an answer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    Say(&'static str),
    /// "Heal 40 HP (12 gold)", from the player's health and gold.
    HealOffer,
}

/// One answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub label: Label,
    pub when: Condition,
    pub option: DialogueOption,
}

/// An entry in a node's answer list: one answer, or a list built from the player's things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choices {
    One(Choice),
    /// One answer per carried unread rune: the rune teacher reads it (`SafeRead`).
    UnreadRunes {
        next: Next,
    },
    /// One answer per cursed slot of the equipped gear: the rune teacher lifts it.
    Curses {
        next: Next,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogueNode {
    pub id: &'static str,
    pub line: Line,
    pub choices: &'static [Choices],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogueTree {
    /// The NPC it belongs to (`core::grid::npc`).
    pub npc: &'static str,
    /// The NPC's display name.
    pub title: &'static str,
    /// Where a conversation starts: the first entry whose condition holds.
    pub entries: &'static [(Condition, &'static str)],
    pub nodes: &'static [DialogueNode],
}

impl DialogueTree {
    pub fn node(&self, id: &str) -> Option<&DialogueNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The node a conversation starts at, for the player described by `ctx`.
    pub fn entry(&self, ctx: &Ctx) -> &'static str {
        self.entries
            .iter()
            .find(|(condition, _)| ctx.holds(*condition))
            .map_or(self.nodes[0].id, |(_, node)| node)
    }
}

// ------------------------------------------------------------------------------ builders

/// Short constructors so the trees below read like a script.
const fn say(label: &'static str, action: DialogueAction, next: Next) -> Choices {
    when(Condition::Always, label, action, next)
}

const fn when(
    condition: Condition,
    label: &'static str,
    action: DialogueAction,
    next: Next,
) -> Choices {
    Choices::One(Choice {
        label: Label::Say(label),
        when: condition,
        option: DialogueOption { action, next },
    })
}

const fn goto(label: &'static str, node: &'static str) -> Choices {
    say(label, DialogueAction::None, Next::Node(node))
}

const fn bye(label: &'static str) -> Choices {
    say(label, DialogueAction::None, Next::End)
}

const fn node(id: &'static str, line: &'static str, choices: &'static [Choices]) -> DialogueNode {
    DialogueNode {
        id,
        line: Line::Say(line),
        choices,
    }
}

const fn dynamic(id: &'static str, line: Dynamic, choices: &'static [Choices]) -> DialogueNode {
    DialogueNode {
        id,
        line: Line::Dynamic(line),
        choices,
    }
}

// ------------------------------------------------------------------------------ the trees

/// The greeter on floor 0: tutorial or preset kit, then the Tower Key.
pub const GREETER: DialogueTree = DialogueTree {
    npc: npc::GREETER,
    title: "Greeter",
    entries: &[
        (Condition::HasTowerKey, "farewell"),
        (Condition::InTutorial, "lessons"),
        (Condition::Always, "welcome"),
    ],
    nodes: &[
        node(
            "welcome",
            "Welcome to the tower, climber. It grows down, not up, and the stairs on the \
             terrace only open for those who carry the Tower Key. I can teach you how to \
             survive down there, or hand you a kit and wish you luck.",
            &[
                goto("Teach me. (Tutorial)", "tutorial_weapon"),
                goto("Just give me a kit.", "kit_weapon"),
                bye("Not now."),
            ],
        ),
        node(
            "kit_weapon",
            "Every climber needs a weapon. Which will it be?",
            &[
                say(
                    "The sword.",
                    DialogueAction::TakeKit(SWORD_ITEM),
                    Next::Node("kit_given"),
                ),
                say(
                    "The staff.",
                    DialogueAction::TakeKit(STAFF_ITEM),
                    Next::Node("kit_given"),
                ),
                goto("Let me think.", "welcome"),
            ],
        ),
        node(
            "kit_given",
            "There you go: your weapon, some clothes, two healing potions, a little gold and \
             the Tower Key. The stairs are up on the terrace to the north. Don't die too fast.",
            &[bye("Thank you.")],
        ),
        node(
            "tutorial_weapon",
            "Good. First, pick the weapon you will learn with. It's yours to keep.",
            &[
                say(
                    "The sword.",
                    DialogueAction::StartTutorial(SWORD_ITEM),
                    Next::Node("lessons"),
                ),
                say(
                    "The staff.",
                    DialogueAction::StartTutorial(STAFF_ITEM),
                    Next::Node("lessons"),
                ),
                goto("Back.", "welcome"),
            ],
        ),
        dynamic(
            "lessons",
            Dynamic::TutorialChecklist,
            &[
                when(
                    Condition::TutorialComplete,
                    "I've done it all.",
                    DialogueAction::FinishTutorial,
                    Next::Node("graduated"),
                ),
                when(
                    Condition::TutorialIncomplete,
                    "I'm on it.",
                    DialogueAction::None,
                    Next::End,
                ),
                when(
                    Condition::TutorialIncomplete,
                    "Skip the rest, just give me the key.",
                    DialogueAction::SkipTutorial,
                    Next::Node("skipped"),
                ),
            ],
        ),
        node(
            "graduated",
            "Well done! You have done more than most before their first step down. Take the \
             Tower Key, some clothes, two healing potions and a purse for your trouble.",
            &[bye("Thank you.")],
        ),
        node(
            "skipped",
            "Impatient, eh? Fine: the Tower Key, some clothes, two healing potions and a \
             little gold. The stairs are up on the terrace to the north.",
            &[bye("Thanks.")],
        ),
        node(
            "farewell",
            "The stairs are up on the terrace to the north, and your key opens them. \
             Good luck down there.",
            &[bye("Goodbye.")],
        ),
    ],
};

/// The city merchant: trade.
pub const MERCHANT: DialogueTree = DialogueTree {
    npc: npc::MERCHANT,
    title: "Merchant",
    entries: &[(Condition::Always, "hello")],
    nodes: &[node(
        "hello",
        "Welcome, welcome! Potions, gear, keys... everything a climber needs, at honest \
         prices. Mostly honest.",
        &[
            say(
                "Show me your wares.",
                DialogueAction::Trade(npc::MERCHANT),
                Next::End,
            ),
            bye("Goodbye."),
        ],
    )],
};

/// The tavern keeper: food and drink (a shop), and rumours about the bosses below.
pub const TAVERN_KEEPER: DialogueTree = DialogueTree {
    npc: npc::TAVERN_KEEPER,
    title: "Tavern Keeper",
    entries: &[(Condition::Always, "hello")],
    nodes: &[
        node(
            "hello",
            "Sit down, rest your feet. Food, drinks and gossip, all fresh.",
            &[
                say(
                    "Food and drink.",
                    DialogueAction::Trade(npc::TAVERN_KEEPER),
                    Next::End,
                ),
                goto("Heard any rumours?", "rumours"),
                bye("Goodbye."),
            ],
        ),
        dynamic(
            "rumours",
            Dynamic::BossHint,
            &[goto("Anything else?", "hello"), bye("Thanks. Goodbye.")],
        ),
    ],
};

/// The healer: heals for gold.
pub const HEALER: DialogueTree = DialogueTree {
    npc: npc::HEALER,
    title: "Healer",
    entries: &[(Condition::Always, "hello")],
    nodes: &[dynamic(
        "hello",
        Dynamic::HealerGreeting,
        &[
            Choices::One(Choice {
                label: Label::HealOffer,
                when: Condition::Hurt,
                option: DialogueOption {
                    action: DialogueAction::Heal,
                    next: Next::Node("hello"),
                },
            }),
            bye("Goodbye."),
        ],
    )],
};

/// The rune teacher: safe rune readings and curse removal, for a fee (the runes module does
/// the work and takes the gold).
pub const RUNE_TEACHER: DialogueTree = DialogueTree {
    npc: npc::RUNE_TEACHER,
    title: "Rune Teacher",
    entries: &[(Condition::Always, "hello")],
    nodes: &[
        node(
            "hello",
            "Runes are knowledge, climber. Read one above your skill and it may bite. I read \
             them safely, for a fee, and I lift the curses that bad inscriptions leave behind.",
            &[
                goto("Read a rune for me.", "read"),
                goto("Lift a curse.", "curses"),
                bye("Goodbye."),
            ],
        ),
        dynamic(
            "read",
            Dynamic::ReadIntro,
            &[
                Choices::UnreadRunes {
                    next: Next::Node("read"),
                },
                goto("Back.", "hello"),
            ],
        ),
        dynamic(
            "curses",
            Dynamic::CurseIntro,
            &[
                Choices::Curses {
                    next: Next::Node("curses"),
                },
                goto("Back.", "hello"),
            ],
        ),
    ],
};

/// Every NPC's tree.
pub const TREES: [&DialogueTree; 5] = [&GREETER, &MERCHANT, &TAVERN_KEEPER, &HEALER, &RUNE_TEACHER];

/// The dialogue tree of the NPC called `npc` (a `core::grid::npc` name).
pub fn tree_for(npc: &str) -> Option<&'static DialogueTree> {
    TREES.into_iter().find(|t| t.npc == npc)
}

// ------------------------------------------------------------------------------ context

/// A read-only snapshot of everything a dialogue line or answer may depend on.
pub struct Ctx<'a> {
    /// The current floor.
    pub depth: u32,
    pub run: Option<&'a RunState>,
    pub tutorial: Option<&'a Tutorial>,
    pub health: Option<&'a Health>,
    pub gold: u32,
    pub inventory: Option<&'a Inventory>,
    pub equipment: Option<&'a Equipment>,
    pub items: &'a Registry<ItemDef>,
    pub abilities: &'a Registry<AbilityDef>,
    pub monsters: Option<&'a Registry<MonsterDef>>,
}

impl Ctx<'_> {
    /// Whether the player carries a Tower Key (any item whose kind is `Key(Tower)`).
    pub fn has_tower_key(&self) -> bool {
        self.inventory.is_some_and(|inventory| {
            inventory.slots.iter().any(|slot| {
                let item = match slot {
                    InventorySlot::Stack { item, .. } => *item,
                    InventorySlot::Unique(instance) => instance.item,
                };
                self.items
                    .get(item)
                    .is_some_and(|def| matches!(def.kind, ItemKind::Key(KeyKind::Tower)))
            })
        })
    }

    pub fn is_hurt(&self) -> bool {
        self.health.is_some_and(|h| h.current < h.max)
    }

    pub fn holds(&self, condition: Condition) -> bool {
        match condition {
            Condition::Always => true,
            Condition::HasTowerKey => self.has_tower_key(),
            Condition::InTutorial => self.tutorial.is_some(),
            Condition::TutorialComplete => self.tutorial.is_some_and(|t| t.is_complete()),
            Condition::TutorialIncomplete => self.tutorial.is_some_and(|t| !t.is_complete()),
            Condition::Hurt => self.is_hurt(),
        }
    }

    /// The carried runes whose ability isn't known yet, each once, in bag order.
    pub fn unread_runes(&self) -> Vec<&ItemDef> {
        let Some(inventory) = self.inventory else {
            return Vec::new();
        };
        let known = |def: &ItemDef| match &def.kind {
            ItemKind::Rune(rune) => self
                .run
                .is_some_and(|r| r.known_abilities.contains(&rune.ability)),
            _ => true,
        };
        let mut runes: Vec<&ItemDef> = Vec::new();
        for slot in &inventory.slots {
            let item = match slot {
                InventorySlot::Stack { item, .. } => *item,
                InventorySlot::Unique(instance) => instance.item,
            };
            let Some(def) = self.items.get(item) else {
                continue;
            };
            if !known(def) && !runes.iter().any(|r| r.id == def.id) {
                runes.push(def);
            }
        }
        runes
    }

    /// The cursed slots of the equipped weapon and armor, with their curse.
    pub fn cursed_slots(&self) -> Vec<(RuneSlot, &AbilityDef)> {
        let Some(equipment) = self.equipment else {
            return Vec::new();
        };
        let mut slots = Vec::new();
        for (item, instance) in [
            (EquipSlot::Weapon, &equipment.weapon),
            (EquipSlot::Armor, &equipment.armor),
        ] {
            let Some(instance) = instance else {
                continue;
            };
            let lists = [
                (AbilityKind::Active, instance.active_inscriptions.len()),
                (AbilityKind::Passive, instance.passive_inscriptions.len()),
            ];
            for (kind, count) in lists {
                for index in 0..count {
                    let slot = RuneSlot::new(item, kind, index);
                    if let Some(Inscription::Cursed(curse)) = inscription_at(equipment, slot)
                        && let Some(def) = self.abilities.get(curse)
                    {
                        slots.push((slot, def));
                    }
                }
            }
        }
        slots
    }
}

// ------------------------------------------------------------------------------ the view

/// What the dialogue box shows for one node: plain data, compared to decide whether the window
/// needs rebuilding.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueView {
    pub line: String,
    pub options: Vec<(String, DialogueOption)>,
}

impl DialogueView {
    /// The option whose label is `label` (tests and demos pick answers by their text).
    pub fn option(&self, label: &str) -> Option<DialogueOption> {
        self.options
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, option)| *option)
    }

    pub fn offers(&self, option: DialogueOption) -> bool {
        self.options.iter().any(|(_, o)| *o == option)
    }
}

/// Turns `node` into what the dialogue box shows to the player described by `ctx`.
pub fn view(node: &DialogueNode, ctx: &Ctx) -> DialogueView {
    let line = match node.line {
        Line::Say(text) => text.to_string(),
        Line::Dynamic(dynamic) => dynamic_line(dynamic, ctx),
    };
    let mut options = Vec::new();
    for choices in node.choices {
        match *choices {
            Choices::One(choice) => {
                if ctx.holds(choice.when) {
                    options.push((label_text(choice.label, ctx), choice.option));
                }
            }
            Choices::UnreadRunes { next } => {
                for rune in ctx.unread_runes() {
                    let fee = safe_reading_fee(rune.tier, ctx.depth);
                    let name = item_display_name(rune, ctx.run);
                    options.push((
                        format!("Read the {name} (tier {}): {fee} gold", rune.tier),
                        DialogueOption {
                            action: DialogueAction::SafeRead(rune.id),
                            next,
                        },
                    ));
                }
            }
            Choices::Curses { next } => {
                for (slot, curse) in ctx.cursed_slots() {
                    let fee = curse_removal_fee(curse.tier, ctx.depth);
                    options.push((
                        format!("{}: {} ({fee} gold)", slot.label(), curse.name),
                        DialogueOption {
                            action: DialogueAction::RemoveCurse {
                                item: slot.item,
                                kind: slot.kind,
                                index: slot.index,
                            },
                            next,
                        },
                    ));
                }
            }
        }
    }
    DialogueView { line, options }
}

fn label_text(label: Label, ctx: &Ctx) -> String {
    match label {
        Label::Say(text) => text.to_string(),
        Label::HealOffer => {
            let quote = ctx
                .health
                .and_then(|h| heal_quote(h.current, h.max, ctx.gold, ctx.depth));
            match quote {
                Some(q) => format!("Heal {:.0} HP ({} gold)", q.amount.ceil(), q.fee),
                None => "Heal me. (You can't afford it.)".into(),
            }
        }
    }
}

fn dynamic_line(dynamic: Dynamic, ctx: &Ctx) -> String {
    match dynamic {
        Dynamic::TutorialChecklist => match ctx.tutorial {
            Some(tutorial) if tutorial.is_complete() => {
                format!("Look at you! Every lesson done:\n{}", tutorial.checklist())
            }
            Some(tutorial) => format!(
                "Here is what to do. Come back to me when it's all done.\n{}",
                tutorial.checklist()
            ),
            None => "Come back whenever you like.".into(),
        },
        Dynamic::BossHint => match ctx.run {
            Some(run) => {
                let name = |id| {
                    ctx.monsters
                        .and_then(|m| m.get(id))
                        .map_or("nameless thing", |def| def.name)
                };
                boss_hint(&run.plan, ctx.depth, name)
            }
            None => "Quiet times. Nobody tells me anything.".into(),
        },
        Dynamic::HealerGreeting => {
            if ctx.is_hurt() {
                "You're hurt. Let me see to those wounds; my herbs aren't free, mind you.".into()
            } else {
                "You look healthy enough. Come back when the tower bites.".into()
            }
        }
        Dynamic::ReadIntro => {
            if ctx.unread_runes().is_empty() {
                "You carry no unread runes. Bring me one and I'll read it for you.".into()
            } else {
                "Which rune shall I read? The price depends on its tier.".into()
            }
        }
        Dynamic::CurseIntro => {
            if ctx.cursed_slots().is_empty() {
                "Your gear carries no curse. Count yourself lucky.".into()
            } else {
                "Show me the cursed slot. The darker the curse, the higher the price.".into()
            }
        }
    }
}
