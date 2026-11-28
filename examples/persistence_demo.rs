//! Persistence demo: profiles, run saves, Continue, leaderboard, settings and past life, all
//! surviving a restart.
//!
//! `cargo run --example persistence_demo`
//!
//! The demo pretends to be the rest of the game: it spawns a simple player, "descends" floors
//! (sending `FloorGenerated` like `world_gen` will) and ends runs (sending `RunEnded`). Close
//! the window at any point and run it again: everything comes back.
//!
//! Keys (shown on screen too):
//! - Main menu: `1` `2` `3` select a profile (creates it if the slot is empty), `X` delete the
//!   selected profile, `N` new run, `C` continue, `M` toggle the move mouse button (a setting).
//! - In a run: `D` descend (the player gains gold, XP, a stat point and an item, the run is
//!   saved), `K` die, `V` win, `Q` quit to the menu (no save: you resume at the floor start).
//! - Run over: `Enter` back to the menu.
//!
//! Saves go to `target/persistence_demo_saves/` (or `PROJECT_X_SAVE_DIR`), so the real game's
//! saves are never touched. Delete that folder to start over.
//!
//! `DEMO_KEYS="1 n d d q"` plays those keys automatically (one every 0.3 s), then quits after
//! printing the screen to the log. Run it twice to see a restart:
//! `DEMO_KEYS="1 n d d d q" cargo run --example persistence_demo` then
//! `DEMO_KEYS="c d k enter" cargo run --example persistence_demo`.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::PathBuf;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use project_x::content::BaseContentPlugin;
use project_x::content::characters::WANDERER;
use project_x::content::items::{HEALING_POTION, SWORD_ITEM};
use project_x::content::skills::FORAGING;
use project_x::core::CorePlugin;
use project_x::core::components::{Health, Player};
use project_x::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemInstance};
use project_x::core::messages::{FloorGenerated, RunEnded};
use project_x::core::monsters::CharacterDef;
use project_x::core::races::{RaceDef, starting_stats};
use project_x::core::registry::Registry;
use project_x::core::settings::Settings;
use project_x::core::skills::{Skills, xp_to_next_level};
use project_x::core::states::{AppState, RunState};
use project_x::core::stats::{Stat, Stats};
use project_x::core::status::StatusEffects;
use project_x::persistence::{
    Leaderboard, PersistencePlugin, Profiles, SAVE_DIR_ENV, SaveDir, SaveProblems,
    api::{
        ContinueRunRequested, CreateProfileRequested, DeleteProfileRequested,
        SelectProfileRequested,
    },
};
use project_x::world_gen::api::TravelRequested;

fn main() {
    let save_dir = std::env::var_os(SAVE_DIR_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/persistence_demo_saves"));

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Persistence demo".into(),
                ..default()
            }),
            ..default()
        }))
        // Inserted before the plugin, so `PersistencePlugin` keeps it instead of the default.
        .insert_resource(SaveDir(save_dir))
        .add_plugins((CorePlugin, BaseContentPlugin, PersistencePlugin))
        .insert_resource(Script::from_env())
        .add_message::<Action>()
        .add_systems(Startup, setup)
        .add_systems(OnEnter(AppState::CharacterSelect), skip_character_select)
        .add_systems(
            OnEnter(AppState::InRun),
            (spawn_player, enter_current_floor),
        )
        .add_systems(
            Update,
            (
                read_keys,
                apply_action,
                travel_like_world_gen.run_if(in_state(AppState::InRun)),
                update_screen,
            )
                .chain(),
        )
        .run();
}

/// What a key press does. Keyboard and `DEMO_KEYS` both turn into these.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
enum Action {
    Slot(usize),
    DeleteProfile,
    NewRun,
    Continue,
    ToggleMoveButton,
    Descend,
    Die,
    Win,
    QuitToMenu,
    BackToMenu,
    Exit,
}

impl Action {
    fn from_key(key: KeyCode) -> Option<Self> {
        Some(match key {
            KeyCode::Digit1 => Action::Slot(0),
            KeyCode::Digit2 => Action::Slot(1),
            KeyCode::Digit3 => Action::Slot(2),
            KeyCode::KeyX => Action::DeleteProfile,
            KeyCode::KeyN => Action::NewRun,
            KeyCode::KeyC => Action::Continue,
            KeyCode::KeyM => Action::ToggleMoveButton,
            KeyCode::KeyD => Action::Descend,
            KeyCode::KeyK => Action::Die,
            KeyCode::KeyV => Action::Win,
            KeyCode::KeyQ => Action::QuitToMenu,
            KeyCode::Enter => Action::BackToMenu,
            _ => return None,
        })
    }

    fn from_word(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "1" => Action::Slot(0),
            "2" => Action::Slot(1),
            "3" => Action::Slot(2),
            "x" => Action::DeleteProfile,
            "n" => Action::NewRun,
            "c" => Action::Continue,
            "m" => Action::ToggleMoveButton,
            "d" => Action::Descend,
            "k" => Action::Die,
            "v" => Action::Win,
            "q" => Action::QuitToMenu,
            "enter" => Action::BackToMenu,
            "exit" => Action::Exit,
            _ => return None,
        })
    }
}

/// Keys played automatically from `DEMO_KEYS` (empty = interactive).
#[derive(Resource)]
struct Script {
    actions: VecDeque<Action>,
    timer: Timer,
    active: bool,
}

impl Script {
    fn from_env() -> Self {
        let mut actions: VecDeque<Action> = std::env::var("DEMO_KEYS")
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|word| {
                let action = Action::from_word(word);
                if action.is_none() {
                    warn!("DEMO_KEYS: unknown key {word:?}");
                }
                action
            })
            .collect();
        let active = !actions.is_empty();
        if active && actions.back() != Some(&Action::Exit) {
            actions.push_back(Action::Exit);
        }
        Self {
            actions,
            timer: Timer::from_seconds(0.3, TimerMode::Once),
            active,
        }
    }
}

#[derive(Component)]
struct Screen;

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Screen,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        Node {
            margin: UiRect::all(px(16)),
            ..default()
        },
    ));
}

/// Keyboard or script -> `Action` messages.
fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mut script: ResMut<Script>,
    mut actions: MessageWriter<Action>,
) {
    for &key in keys.get_just_pressed() {
        if let Some(action) = Action::from_key(key) {
            actions.write(action);
        }
    }
    // Real time: the script keeps going even while gameplay time is paused. The timer restarts
    // after each key, so a slow frame (e.g. the first one) can't make two keys land together.
    if script.active
        && script.timer.tick(time.delta()).is_finished()
        && let Some(action) = script.actions.pop_front()
    {
        script.timer.reset();
        info!("DEMO_KEYS: {action:?}");
        actions.write(action);
    }
}

/// All the messages `apply_action` sends, bundled into one system parameter.
///
/// `#[derive(SystemParam)]` lets a struct of system parameters be used as a single parameter.
/// `'w` is the lifetime of the borrowed world data; Bevy fills it in when the system runs.
#[derive(SystemParam)]
struct Writers<'w> {
    create: MessageWriter<'w, CreateProfileRequested>,
    select: MessageWriter<'w, SelectProfileRequested>,
    delete: MessageWriter<'w, DeleteProfileRequested>,
    continue_run: MessageWriter<'w, ContinueRunRequested>,
    floor: MessageWriter<'w, FloorGenerated>,
    ended: MessageWriter<'w, RunEnded>,
    exit: MessageWriter<'w, AppExit>,
}

/// Does what the action means in the current state, by sending the same messages the real
/// UI and gameplay modules will send.
#[allow(clippy::too_many_arguments)]
fn apply_action(
    mut actions: MessageReader<Action>,
    state: Res<State<AppState>>,
    mut next_state: ResMut<NextState<AppState>>,
    profiles: Res<Profiles>,
    mut settings: ResMut<Settings>,
    mut run: Option<ResMut<RunState>>,
    mut players: Query<
        (
            &mut Gold,
            &mut Health,
            &mut Skills,
            &mut Stats,
            &mut Inventory,
        ),
        With<Player>,
    >,
    mut writers: Writers,
    screen: Query<&Text, With<Screen>>,
) {
    let Writers {
        create,
        select,
        delete,
        continue_run,
        floor,
        ended,
        exit,
    } = &mut writers;
    for &action in actions.read() {
        match (state.get(), action) {
            (_, Action::Exit) => {
                if let Ok(text) = screen.single() {
                    info!("final screen:\n{}", text.0);
                }
                exit.write(AppExit::Success);
            }
            (AppState::MainMenu, Action::Slot(slot)) => {
                if profiles.get(slot).is_some() {
                    select.write(SelectProfileRequested { slot });
                } else {
                    create.write(CreateProfileRequested {
                        slot,
                        name: format!("Hero {}", slot + 1),
                    });
                }
            }
            (AppState::MainMenu, Action::DeleteProfile) => {
                if let Some(slot) = profiles.active {
                    delete.write(DeleteProfileRequested { slot });
                }
            }
            (AppState::MainMenu, Action::NewRun) if profiles.active.is_some() => {
                next_state.set(AppState::CharacterSelect);
            }
            (AppState::MainMenu, Action::Continue) => {
                continue_run.write(ContinueRunRequested);
            }
            (AppState::MainMenu, Action::ToggleMoveButton) => {
                // Changing the resource is all a settings menu has to do.
                settings.move_button = if settings.move_button == MouseButton::Left {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
            }
            (AppState::InRun, Action::Descend) => {
                let Some(run) = run.as_mut() else { continue };
                // The greeter on floor 0 would hand out the weapon.
                run.weapon.get_or_insert(SWORD_ITEM);
                run.depth += 1;
                // Pretend the floor was eventful (normally other modules do all this).
                for (mut gold, mut health, mut skills, mut stats, mut inventory) in &mut players {
                    gold.0 += 10 + 5 * run.depth;
                    health.current = (health.current - 7.0).max(1.0);
                    let foraging = skills.get_mut(FORAGING);
                    foraging.xp += 40.0;
                    while foraging.xp >= xp_to_next_level(foraging.level) {
                        foraging.xp -= xp_to_next_level(foraging.level);
                        foraging.level += 1;
                    }
                    stats.trained[Stat::Strength.index()].value += 1;
                    inventory.slots.push(InventorySlot::Stack {
                        item: HEALING_POTION,
                        amount: 1,
                    });
                }
                floor.write(FloorGenerated { depth: run.depth });
            }
            (AppState::InRun, Action::Die | Action::Win) => {
                let Some(run) = run.as_ref() else { continue };
                let victory = action == Action::Win;
                ended.write(RunEnded {
                    victory,
                    depth: run.depth,
                    elapsed_secs: run.elapsed_secs,
                    cause: (!victory).then(|| "Slain by a demo slime".to_string()),
                });
                next_state.set(AppState::RunOver);
            }
            (AppState::InRun, Action::QuitToMenu) | (AppState::RunOver, Action::BackToMenu) => {
                next_state.set(AppState::MainMenu);
            }
            _ => {}
        }
    }
}

/// The real game picks a character here; the demo always plays the Wanderer.
fn skip_character_select(mut next_state: ResMut<NextState<AppState>>) {
    next_state.set(AppState::InRun);
}

/// Stand-in for the `player` module: a fresh player for every run. On "Continue",
/// persistence then overwrites these components with the saved ones.
fn spawn_player(
    mut commands: Commands,
    characters: Res<Registry<CharacterDef>>,
    races: Res<Registry<RaceDef>>,
) {
    let max_health = characters.get(WANDERER).map_or(100.0, |c| c.max_health);
    let starting_stats = starting_stats(&characters, &races, WANDERER).unwrap_or([10; 5]);
    commands.spawn((
        Player,
        Health::new(max_health),
        Stats::new(starting_stats),
        Skills::default(),
        Inventory::default(),
        Equipment {
            weapon: Some(ItemInstance::new(SWORD_ITEM)),
            ..default()
        },
        Gold(0),
        StatusEffects::default(),
        // Cleaned up automatically when the run is left.
        DespawnOnExit(AppState::InRun),
    ));
}

/// Stand-in for `world_gen`: "builds" the current floor when a run starts.
fn enter_current_floor(run: Res<RunState>, mut floor: MessageWriter<FloorGenerated>) {
    floor.write(FloorGenerated { depth: run.depth });
}

/// Stand-in for `world_gen`: `TravelRequested` (sent by persistence after "Continue") builds
/// that floor and announces it, which saves the run again.
fn travel_like_world_gen(
    mut travels: MessageReader<TravelRequested>,
    mut run: ResMut<RunState>,
    mut floor: MessageWriter<FloorGenerated>,
) {
    for travel in travels.read() {
        run.depth = travel.depth;
        floor.write(FloorGenerated {
            depth: travel.depth,
        });
    }
}

/// Redraws the whole screen from the resources every frame (simple, and plenty fast here).
#[allow(clippy::too_many_arguments)]
fn update_screen(
    mut screen: Query<&mut Text, With<Screen>>,
    state: Res<State<AppState>>,
    save_dir: Res<SaveDir>,
    profiles: Res<Profiles>,
    leaderboard: Res<Leaderboard>,
    problems: Res<SaveProblems>,
    settings: Res<Settings>,
    run: Option<Res<RunState>>,
    players: Query<(&Gold, &Health, &Skills, &Stats, &Inventory), With<Player>>,
) {
    let Ok(mut text) = screen.single_mut() else {
        return;
    };
    let mut s = String::new();
    // `write!` into a `String` can't fail, hence the `.ok()`s.
    writeln!(s, "PERSISTENCE DEMO    state: {:?}", state.get()).ok();
    writeln!(s, "saves in {}", save_dir.path().display()).ok();
    s.push('\n');

    writeln!(s, "PROFILES").ok();
    for (slot, profile) in profiles.iter() {
        let marker = if profiles.active == Some(slot) {
            ">"
        } else {
            " "
        };
        let Some(p) = profile else {
            writeln!(s, "{marker} [{}] empty", slot + 1).ok();
            continue;
        };
        let run = match &p.run {
            Some(save) => format!(
                "run in progress: floor {}, {:.0}s",
                save.run.depth, save.run.elapsed_secs
            ),
            None => "no run".into(),
        };
        writeln!(
            s,
            "{marker} [{}] {}: {} runs, {} wins, best floor {}, {run}",
            slot + 1,
            p.name,
            p.stats.runs,
            p.stats.victories,
            p.stats.best_depth,
        )
        .ok();
        match &p.past_life {
            Some(life) => {
                let mut skills: Vec<_> = life.skill_xp.iter().collect();
                skills.sort_by_key(|(id, _)| **id);
                let mut stats: Vec<_> = life.stat_xp.iter().collect();
                stats.sort_by_key(|(stat, _)| stat.index());
                writeln!(
                    s,
                    "      past life: {} died on floor {}, skill XP {:?}, stat XP {:?}",
                    life.character, life.depth_reached, skills, stats
                )
                .ok();
            }
            None => {
                writeln!(s, "      past life: none yet").ok();
            }
        }
    }
    writeln!(
        s,
        "settings: move with {:?} mouse button",
        settings.move_button
    )
    .ok();
    s.push('\n');

    if *state.get() == AppState::InRun
        && let Some(run) = &run
    {
        writeln!(
            s,
            "RUN  seed {}  floor {}  {:.1}s",
            run.seed, run.depth, run.elapsed_secs
        )
        .ok();
        for (gold, health, skills, stats, inventory) in &players {
            writeln!(
                s,
                "player: {:.0}/{:.0} HP, {} gold, Foraging {}, Strength {}, {} item slots",
                health.current,
                health.max,
                gold.0,
                skills.level(FORAGING),
                stats.trained(Stat::Strength),
                inventory.slots.len(),
            )
            .ok();
        }
        s.push('\n');
    }

    writeln!(s, "LEADERBOARD").ok();
    if leaderboard.entries.is_empty() {
        writeln!(s, "  (no finished runs)").ok();
    }
    for (rank, e) in leaderboard.entries.iter().take(8).enumerate() {
        writeln!(
            s,
            "  {}. {} floor {} in {:.0}s - {} - {} with {} - seed {}",
            rank + 1,
            if e.victory { "VICTORY" } else { "died on" },
            e.depth,
            e.elapsed_secs,
            e.profile.as_deref().unwrap_or("no profile"),
            e.character,
            e.weapon.map_or("no weapon", |w| w.0),
            e.seed,
        )
        .ok();
        if let Some(cause) = &e.cause {
            writeln!(s, "       {cause}").ok();
        }
    }

    if !problems.0.is_empty() {
        s.push('\n');
        writeln!(s, "SAVE PROBLEMS").ok();
        for problem in &problems.0 {
            writeln!(s, "  {problem}").ok();
        }
    }

    s.push('\n');
    let help = match state.get() {
        AppState::MainMenu => {
            "1/2/3 select or create profile   X delete selected   N new run   C continue   M toggle move button"
        }
        AppState::InRun => "D descend (saves)   K die   V win   Q quit to menu",
        AppState::RunOver => "Enter: back to menu",
        AppState::CharacterSelect => "",
    };
    s.push_str(help);
    text.0 = s;
}
