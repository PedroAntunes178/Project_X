//! UI demo: every screen around a run, the HUD, the pause blur and the inventory window.
//!
//! `cargo run --example ui_demo`
//!
//! The whole game runs, except `persistence`: the demo fills in sample profiles and a sample
//! leaderboard instead of reading your real saves, and fakes the profile requests (create,
//! select, delete) so the profile slots work without touching any files. Continue needs real
//! saves: try it with `cargo run`.
//!
//! In a run, these keys fake what gameplay would do:
//! - `F1`: receive a kit (potions, a rune, armor, a backpack, a sword with Power Strike on Q,
//!   gold). The Spoiled Brew gets identified, so it can coat your weapon.
//! - `F2`: statuses (burning, a poisoned blade with charges, strengthened).
//! - `F3`: toasts (a level-up, "you can't use that").
//! - `F4`: take 20 damage. `F6`: end the run (run-over screen).
//! - The real keys work too: Q (cast), 1-4 (quick slots), I (inventory), Esc (pause),
//!   Space (map).
//!
//! `SCREENSHOT=out.png SCREEN=<screen> cargo run --example ui_demo` clicks its way to a screen,
//! saves a screenshot and quits. Screens: `menu` (default), `leaderboard`, `settings`,
//! `profile`, `select`, `hud`, `inventory`, `pause`, `pause-settings`, `runover`.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::ui_widgets::{Activate, Button};
use project_x::animation::AnimationPlugin;
use project_x::art::ArtPlugin;
use project_x::audio::SoundPlugin;
use project_x::camera::CameraPlugin;
use project_x::chests::ChestsPlugin;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::abilities::POWER_STRIKE;
use project_x::content::characters::WANDERER;
use project_x::content::items::{
    BASIC_BACKPACK, FREEZING_POTION, HEALING_POTION, IRON_MAIL, RETURNING_FEATHER,
    RUNE_ARCANE_BOLT, SPOILED_BREW, SWORD_ITEM,
};
use project_x::content::skills::SWORD;
use project_x::content::statuses::{BURNING, POISONED_BLADE, STRENGTHENED};
use project_x::core::CorePlugin;
use project_x::core::abilities::Inscription;
use project_x::core::components::Player;
use project_x::core::ids::ItemId;
use project_x::core::items::{ItemDef, ItemInstance, PotionKnowledge};
use project_x::core::messages::{
    ApplyStatus, DamageKind, DamageRequested, GoldGained, ItemGained, RunEnded,
};
use project_x::core::profiles::{
    Leaderboard, LeaderboardEntry, Profile, ProfileStats, Profiles, RunSave, SaveProblems,
};
use project_x::core::registry::Registry;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::TowerPlan;
use project_x::crafting::CraftingPlugin;
use project_x::effects::EffectsPlugin;
use project_x::effects::api::{ItemUseRefused, PotionIdentified, ReturnBlocked, UseRefusal};
use project_x::enemies::EnemiesPlugin;
use project_x::foraging::ForagingPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::map::MapPlugin;
use project_x::merchants::MerchantsPlugin;
use project_x::npcs::NpcsPlugin;
use project_x::persistence::api::{
    CreateProfileRequested, DeleteProfileRequested, SelectProfileRequested,
};
use project_x::player::PlayerPlugin;
use project_x::progression::ProgressionPlugin;
use project_x::progression::api::SkillLeveledUp;
use project_x::runes::RunesPlugin;
use project_x::terrain::TerrainPlugin;
use project_x::ui::UiPlugin;
use project_x::world_gen::WorldGenPlugin;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Project X: UI demo".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
    .add_plugins((
        CameraPlugin,
        PlayerPlugin,
        WorldGenPlugin,
        TerrainPlugin,
        ForagingPlugin,
        InventoryPlugin,
        ProgressionPlugin,
        CombatPlugin,
        EnemiesPlugin,
        CraftingPlugin,
    ))
    .add_plugins((
        UiPlugin,
        AnimationPlugin,
        SoundPlugin,
        RunesPlugin,
        NpcsPlugin,
        MerchantsPlugin,
        MapPlugin,
        ChestsPlugin,
        EffectsPlugin,
    ))
    // Persistence isn't added: register its messages ourselves, and fake its work.
    .add_plugins(project_x::persistence::api::register)
    .insert_resource(sample_profiles())
    .insert_resource(sample_leaderboard())
    .init_resource::<SaveProblems>()
    .add_systems(Update, (fake_persistence, demo_keys))
    .add_systems(PreUpdate, scripted_screenshot.after(InputSystems));
    if std::env::var("SKIP_MENU").is_ok() {
        app.insert_state(AppState::InRun);
    }
    app.run();
}

// ------------------------------------------------------------------------------ sample data

fn sample_profiles() -> Profiles {
    let mut veteran = Profile::new("Aria");
    veteran.stats = ProfileStats {
        runs: 14,
        victories: 1,
        best_depth: 31,
        play_secs: 5.0 * 3600.0 + 1260.0,
    };
    veteran.run = Some(RunSave {
        run: RunState {
            depth: 6,
            ..RunState::new(
                7,
                WANDERER,
                TowerPlan::default(),
                PotionKnowledge::default(),
            )
        },
        players: Vec::new(),
    });
    let mut newcomer = Profile::new("Bram");
    newcomer.stats = ProfileStats {
        runs: 2,
        victories: 0,
        best_depth: 4,
        play_secs: 1500.0,
    };
    Profiles {
        slots: [Some(veteran), Some(newcomer), None],
        active: Some(0),
    }
}

fn sample_leaderboard() -> Leaderboard {
    let entry =
        |profile: &str, victory, depth, secs, weapon, cause: Option<&str>, seed| LeaderboardEntry {
            profile: Some(profile.into()),
            victory,
            depth,
            elapsed_secs: secs,
            seed,
            character: WANDERER,
            party: Vec::new(),
            weapon: Some(weapon),
            cause: cause.map(Into::into),
            ended_at: 0,
        };
    let mut board = Leaderboard::default();
    for e in [
        entry("Aria", true, 40, 9_840.0, SWORD_ITEM, None, 1234),
        entry(
            "Aria",
            false,
            31,
            6_210.0,
            SWORD_ITEM,
            Some("Slain by Stone Warden"),
            98_765,
        ),
        entry(
            "Bram",
            false,
            4,
            640.0,
            ItemId("staff"),
            Some("Slain by Ruin Rat"),
            555,
        ),
        entry(
            "Aria",
            false,
            12,
            2_400.0,
            ItemId("staff"),
            Some("Burned to death"),
            4_242,
        ),
    ] {
        board.add(e);
    }
    board
}

/// What `persistence` would do with the profile requests, minus the files.
fn fake_persistence(
    mut profiles: ResMut<Profiles>,
    mut create: MessageReader<CreateProfileRequested>,
    mut delete: MessageReader<DeleteProfileRequested>,
    mut select: MessageReader<SelectProfileRequested>,
) {
    for request in create.read() {
        if let Some(slot @ None) = profiles.slots.get_mut(request.slot) {
            *slot = Some(Profile::new(request.name.clone()));
            profiles.active = Some(request.slot);
        }
    }
    for request in delete.read() {
        if let Some(slot) = profiles.slots.get_mut(request.slot) {
            *slot = None;
        }
        if profiles.active == Some(request.slot) {
            profiles.active = None;
        }
    }
    for request in select.read() {
        if profiles.get(request.slot).is_some() {
            profiles.active = Some(request.slot);
        }
    }
}

// ------------------------------------------------------------------------------ fake gameplay

/// The demo's F-keys (see the file's doc comment).
#[allow(clippy::too_many_arguments)]
fn demo_keys(
    keys: Res<ButtonInput<KeyCode>>,
    players: Query<Entity, With<Player>>,
    items: Res<Registry<ItemDef>>,
    run: Option<ResMut<RunState>>,
    mut gains: MessageWriter<ItemGained>,
    mut gold: MessageWriter<GoldGained>,
    mut identified: MessageWriter<PotionIdentified>,
    mut statuses: MessageWriter<ApplyStatus>,
    mut level_ups: MessageWriter<SkillLeveledUp>,
    mut refusals: MessageWriter<ItemUseRefused>,
    mut damage: MessageWriter<DamageRequested>,
    mut ended: MessageWriter<RunEnded>,
) {
    let Some(mut run) = run else {
        return;
    };
    for player in &players {
        if keys.just_pressed(KeyCode::F1) {
            for (item, amount) in [
                (HEALING_POTION, 3),
                (FREEZING_POTION, 2),
                (SPOILED_BREW, 2),
                (RETURNING_FEATHER, 1),
                (RUNE_ARCANE_BOLT, 1),
            ] {
                gains.write(ItemGained::stack(player, item, amount));
            }
            for gear in [SWORD_ITEM, IRON_MAIL, BASIC_BACKPACK] {
                let Some(def) = items.get(gear) else {
                    continue;
                };
                let mut instance = ItemInstance::from_def(def);
                if gear == SWORD_ITEM
                    && let Some(first) = instance.active_inscriptions.first_mut()
                {
                    *first = Inscription::Ability(POWER_STRIKE);
                    run.known_abilities.insert(POWER_STRIKE);
                }
                gains.write(ItemGained {
                    entity: player,
                    item: gear,
                    amount: 1,
                    instance: Some(instance),
                });
            }
            gold.write(GoldGained {
                entity: player,
                amount: 125,
            });
            // What `effects` does when a potion gets identified.
            run.potions.identified.insert(SPOILED_BREW);
            identified.write(PotionIdentified {
                potion: SPOILED_BREW,
            });
        }
        if keys.just_pressed(KeyCode::F2) {
            for (status, seconds, charges) in [
                (BURNING, 8.0, None),
                (POISONED_BLADE, 60.0, Some(5)),
                (STRENGTHENED, 90.0, None),
            ] {
                statuses.write(ApplyStatus {
                    target: player,
                    status,
                    seconds,
                    potency: if status == STRENGTHENED { 20.0 } else { 1.0 },
                    charges,
                    source: None,
                });
            }
        }
        if keys.just_pressed(KeyCode::F3) {
            level_ups.write(SkillLeveledUp {
                entity: player,
                skill: SWORD,
                new_level: 2,
            });
            refusals.write(ItemUseRefused {
                user: player,
                item: RETURNING_FEATHER,
                reason: UseRefusal::CantReturn(ReturnBlocked::NoCity),
            });
        }
        if keys.just_pressed(KeyCode::F4) {
            damage.write(DamageRequested {
                source: None,
                target: player,
                amount: 20.0,
                kind: DamageKind::Status,
                trains: None,
            });
        }
    }
    if keys.just_pressed(KeyCode::F6) {
        ended.write(RunEnded {
            victory: false,
            depth: run.depth,
            elapsed_secs: run.elapsed_secs,
            cause: Some("Slain by a demo key".into()),
        });
    }
}

// ------------------------------------------------------------------------------ screenshots

/// One scripted step.
#[derive(Clone, Copy)]
enum Step {
    /// Click the button whose label is this text (the same `Activate` event a mouse click fires).
    Click(&'static str),
    Press(KeyCode),
    Shoot,
    Quit,
}

/// The steps for a screen, each at a time (real seconds since startup).
fn script(screen: &str) -> Vec<(f32, Step)> {
    use Step::*;
    let into_run = vec![(1.5, Click("New Run")), (2.5, Click("Begin"))];
    let in_run_with_stuff = [
        into_run.clone(),
        vec![
            (9.0, Press(KeyCode::F1)),
            (9.5, Press(KeyCode::F2)),
            (10.0, Press(KeyCode::F3)),
            (10.5, Press(KeyCode::F4)),
            (11.0, Press(KeyCode::KeyQ)),
        ],
    ]
    .concat();
    let ending = |at: f32| vec![(at, Shoot), (at + 1.0, Quit)];
    match screen {
        "leaderboard" => [vec![(1.5, Click("Leaderboard"))], ending(3.0)].concat(),
        "settings" => [vec![(1.5, Click("Settings"))], ending(3.0)].concat(),
        "profile" => [vec![(1.5, Click("New profile"))], ending(3.0)].concat(),
        "select" => [vec![(1.5, Click("New Run"))], ending(3.0)].concat(),
        "hud" => [in_run_with_stuff, ending(11.6)].concat(),
        "inventory" => [
            in_run_with_stuff,
            vec![(12.0, Press(KeyCode::KeyI))],
            ending(13.0),
        ]
        .concat(),
        "pause-settings" => [
            in_run_with_stuff,
            vec![(12.0, Press(KeyCode::Escape)), (12.6, Click("Settings"))],
            ending(13.5),
        ]
        .concat(),
        "pause" => [
            in_run_with_stuff,
            vec![(12.0, Press(KeyCode::Escape))],
            ending(13.0),
        ]
        .concat(),
        "runover" => [into_run, vec![(9.0, Press(KeyCode::F6))], ending(11.0)].concat(),
        _ => ending(2.5),
    }
}

/// With `SCREENSHOT=path`: plays `script(SCREEN)` as if a player clicked and pressed keys.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut step: Local<usize>,
    mut held: Local<Option<KeyCode>>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    buttons: Query<(Entity, &Children), With<Button>>,
    texts: Query<&Text>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    // Release last frame's key, so the next press is a fresh "just pressed".
    if let Some(key) = held.take() {
        keyboard.release(key);
    }
    let screen = std::env::var("SCREEN").unwrap_or_else(|_| "menu".into());
    let steps = script(&screen);
    let Some(&(at, action)) = steps.get(*step) else {
        return;
    };
    if time.elapsed_secs() < at {
        return;
    }
    *step += 1;
    match action {
        Step::Click(label) => {
            let button = buttons.iter().find(|(_, children)| {
                children
                    .iter()
                    .any(|child| texts.get(child).is_ok_and(|text| text.0 == label))
            });
            match button {
                Some((entity, _)) => commands.trigger(Activate { entity }),
                None => warn!("ui_demo: no button labelled {label:?}"),
            }
        }
        Step::Press(key) => {
            keyboard.press(key);
            *held = Some(key);
        }
        Step::Shoot => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        Step::Quit => {
            exit.write(AppExit::Success);
        }
    }
}
