//! Reads the game state when F9 is pressed and turns it into `state.ron` and `report.md`.
//!
//! Everything is captured *at the moment F9 is pressed*: in co-op the game keeps running while
//! you type, and the report should describe the moment of the bug, not the moment you hit Enter.

use std::fmt::Write as _;

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::reflect::serde::TypedReflectSerializer;
use ron::ser::PrettyConfig;
use serde::Serialize;

use super::files::{REPORT_FILE, SCREENSHOT_FILE, STATE_FILE, Timestamp};
use super::log_capture::{LogBuffer, MAX_LOG_LINES};
use crate::core::components::{FloorPos, Health, Player};
use crate::core::grid::FloorGrid;
use crate::core::states::{AppState, GameMode, PauseState, RunState};

/// Everything a report needs from the world, taken when F9 was pressed.
pub struct Snapshot {
    pub taken_at: Timestamp,
    /// The full contents of `state.ron`.
    pub state_ron: String,
    /// Short facts for `report.md`.
    pub info: ReportInfo,
    /// `None` when the log capture layer isn't installed (see `log_capture`).
    pub logs: Option<Vec<String>>,
}

/// The facts `report.md` shows at the top. All optional parts are `None` when the resource
/// doesn't exist (e.g. no floor generated yet), so reports work in every state.
pub struct ReportInfo {
    pub app_state: String,
    pub pause_state: Option<String>,
    pub game_mode: String,
    pub run: Option<RunSummary>,
    pub grid: Option<GridSummary>,
    pub players: Vec<PlayerSummary>,
    /// Seconds since the game started (real time, including pauses).
    pub uptime_secs: f64,
    pub frame: Option<u32>,
    pub commit: Option<String>,
}

pub struct RunSummary {
    pub seed: u64,
    pub depth: u32,
    pub total_floors: u32,
    pub floor_kind: Option<String>,
    pub biome: Option<String>,
    pub character: String,
    pub weapon: Option<String>,
    pub elapsed_secs: f32,
}

/// The size and shape of the current floor, without the thousands of points themselves
/// (those can be rebuilt from the seed).
#[derive(Debug, Clone, Serialize)]
pub struct GridSummary {
    pub depth: u32,
    pub points: usize,
    pub walkable_points: usize,
    pub quads: usize,
    pub spawns: usize,
    /// World (x, z) bounding box of all points.
    pub min: (f32, f32),
    pub max: (f32, f32),
    /// Lowest and highest height level.
    pub heights: (u8, u8),
}

impl GridSummary {
    pub fn from_grid(grid: &FloorGrid) -> Self {
        let mut min = (f32::INFINITY, f32::INFINITY);
        let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut heights = (u8::MAX, u8::MIN);
        for point in &grid.points {
            min = (min.0.min(point.pos.x), min.1.min(point.pos.y));
            max = (max.0.max(point.pos.x), max.1.max(point.pos.y));
            heights = (heights.0.min(point.height), heights.1.max(point.height));
        }
        if grid.points.is_empty() {
            // Keep the file free of infinities (RON can't read them back).
            (min, max, heights) = ((0.0, 0.0), (0.0, 0.0), (0, 0));
        }
        Self {
            depth: grid.depth,
            points: grid.len(),
            walkable_points: grid.ids().filter(|&id| grid.is_walkable(id)).count(),
            quads: grid.quads.len(),
            spawns: grid.spawns.len(),
            min,
            max,
            heights,
        }
    }
}

pub struct PlayerSummary {
    pub entity: Entity,
    pub name: Option<String>,
    pub position: Option<Vec3>,
    pub health: Option<(f32, f32)>,
    pub floor_point: Option<u32>,
}

/// Reads everything a report needs. Only reads; the `&mut World` is needed to run queries.
pub fn capture(world: &mut World, taken_at: Timestamp) -> Snapshot {
    let info = ReportInfo {
        app_state: debug_resource::<State<AppState>>(world, |s| format!("{:?}", s.get()))
            .unwrap_or_else(|| "unknown".into()),
        pause_state: debug_resource::<State<PauseState>>(world, |s| format!("{:?}", s.get())),
        game_mode: debug_resource::<GameMode>(world, |m| format!("{m:?}"))
            .unwrap_or_else(|| "unknown".into()),
        run: world.get_resource::<RunState>().map(summarize_run),
        grid: world
            .get_resource::<FloorGrid>()
            .map(GridSummary::from_grid),
        players: player_entities(world)
            .into_iter()
            .map(|e| summarize_player(world, e))
            .collect(),
        uptime_secs: world
            .get_resource::<Time<Real>>()
            .map_or(0.0, |t| t.elapsed_secs_f64()),
        frame: world.get_resource::<FrameCount>().map(|f| f.0),
        commit: git_commit(),
    };
    let state_ron = state_ron(world, &taken_at, &info);
    let logs = world.get_resource::<LogBuffer>().map(LogBuffer::lines);
    Snapshot {
        taken_at,
        state_ron,
        info,
        logs,
    }
}

impl Snapshot {
    /// Used when reading the world went wrong (a panic was caught): the report still gets
    /// written, with the logs, and says what happened.
    pub fn failed(world: &World, taken_at: Timestamp, reason: &str) -> Self {
        Self {
            state_ron: format!("// Reading the game state failed: {reason}\n()\n"),
            info: ReportInfo {
                app_state: format!("unknown ({reason})"),
                pause_state: None,
                game_mode: "unknown".into(),
                run: None,
                grid: None,
                players: Vec::new(),
                uptime_secs: 0.0,
                frame: None,
                commit: None,
            },
            logs: world.get_resource::<LogBuffer>().map(LogBuffer::lines),
            taken_at,
        }
    }
}

fn debug_resource<R: Resource>(world: &World, show: impl Fn(&R) -> String) -> Option<String> {
    world.get_resource::<R>().map(show)
}

fn summarize_run(run: &RunState) -> RunSummary {
    let floor = run.plan.floor(run.depth);
    RunSummary {
        seed: run.seed,
        depth: run.depth,
        total_floors: run.plan.total_floors,
        floor_kind: floor.map(|f| format!("{:?}", f.kind)),
        biome: floor.and_then(|f| f.biome).map(|b| b.to_string()),
        character: run.character.to_string(),
        weapon: run.weapon.map(|w| w.to_string()),
        elapsed_secs: run.elapsed_secs,
    }
}

/// Every entity with `Player`, sorted so reports list them in a stable order.
fn player_entities(world: &mut World) -> Vec<Entity> {
    let mut players: Vec<Entity> = world
        .query_filtered::<Entity, With<Player>>()
        .iter(world)
        .collect();
    players.sort();
    players
}

fn summarize_player(world: &World, entity: Entity) -> PlayerSummary {
    PlayerSummary {
        entity,
        name: world.get::<Name>(entity).map(|n| n.to_string()),
        position: world.get::<Transform>(entity).map(|t| t.translation),
        health: world.get::<Health>(entity).map(|h| (h.current, h.max)),
        floor_point: world.get::<FloorPos>(entity).map(|p| p.0.0),
    }
}

/// The current git commit (`abc1234`, plus `+ uncommitted changes` when the working tree is
/// dirty), so an agent can look at the exact code. `None` outside a git checkout.
fn git_commit() -> Option<String> {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"]).filter(|c| !c.is_empty())?;
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|status| !status.is_empty());
    Some(if dirty {
        format!("{commit} + uncommitted changes")
    } else {
        commit
    })
}

// --- state.ron ---------------------------------------------------------------------------------

fn pretty() -> PrettyConfig {
    PrettyConfig::new().struct_names(true)
}

/// Serializes any serde value to pretty RON, or a RON string describing the error.
fn to_ron<T: Serialize + ?Sized>(value: &T) -> String {
    ron::ser::to_string_pretty(value, pretty())
        .unwrap_or_else(|e| quoted(&format!("<could not serialize: {e}>")))
}

/// A RON string literal (with quotes and escapes).
fn quoted(text: &str) -> String {
    ron::ser::to_string(text).unwrap_or_else(|_| "\"?\"".into())
}

/// Indents every line but the first, so a multi-line value can be nested inside another.
fn indent(text: &str, levels: usize) -> String {
    let pad = "    ".repeat(levels);
    text.lines()
        .enumerate()
        .map(|(i, line)| {
            if i == 0 || line.is_empty() {
                line.to_string()
            } else {
                format!("{pad}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Builds `state.ron`: a RON struct with the states, the whole `RunState`, a summary of the
/// floor grid and every component of every player.
///
/// `RunState` is serialized with serde (it derives `Serialize`). Player components are read
/// with **reflection**, which is how we can save components we've never heard of (ones other
/// modules add later) without listing them here.
fn state_ron(world: &World, taken_at: &Timestamp, info: &ReportInfo) -> String {
    let mut out = String::new();
    // `write!` into a `String` can't fail; `let _ =` just ignores the `Ok`.
    let _ = writeln!(
        out,
        "// Game state when F9 was pressed ({}). Written by src/bug_report.",
        taken_at.human
    );
    let _ = writeln!(
        out,
        "// players: every component of every `Player` entity, read via reflection."
    );
    out.push_str("(\n");
    let mut field = |name: &str, value: &str| {
        let _ = writeln!(out, "    {name}: {},", indent(value, 1));
    };
    field("taken_at", &quoted(&taken_at.human));
    field("app_state", &quoted(&info.app_state));
    field("pause_state", &to_ron(&info.pause_state));
    field("game_mode", &quoted(&info.game_mode));
    field("run_state", &to_ron(&world.get_resource::<RunState>()));
    field("floor_grid", &to_ron(&info.grid));
    let players: Vec<String> = info
        .players
        .iter()
        .map(|p| player_ron(world, p.entity))
        .collect();
    field("players", &list_ron(&players));
    out.push_str(")\n");
    out
}

fn list_ron(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".into();
    }
    let mut out = String::from("[\n");
    for item in items {
        let _ = writeln!(out, "    {},", indent(item, 1));
    }
    out.push(']');
    out
}

/// One player as `(entity: "12v0", components: { "type::Path": value, ... }, not_reflected: [...])`.
fn player_ron(world: &World, entity: Entity) -> String {
    // The type registry knows, for every type that derives `Reflect`, how to look at it
    // without knowing its Rust type at compile time. Bevy registers derived types automatically.
    // It's behind a lock (`read()`) because other threads could register types at the same time.
    let Some(registry) = world.get_resource::<AppTypeRegistry>() else {
        return format!(
            "(entity: {}, error: \"no type registry\")",
            quoted(&entity.to_string())
        );
    };
    let registry = registry.read();

    let mut components: Vec<(String, String)> = Vec::new();
    let mut not_reflected: Vec<String> = Vec::new();
    let Ok(infos) = world.inspect_entity(entity) else {
        return format!(
            "(entity: {}, error: \"despawned\")",
            quoted(&entity.to_string())
        );
    };
    for (_, info) in infos {
        // `get_reflect` hands back the component as `&dyn Reflect` if its type is registered.
        let reflected = info
            .type_id()
            .and_then(|type_id| world.get_reflect(entity, type_id).ok());
        let Some(value) = reflected else {
            not_reflected.push(info.name().to_string());
            continue;
        };
        // The serializer walks the value's fields through reflection and feeds them to RON.
        let serializer = TypedReflectSerializer::new(value.as_partial_reflect(), &registry);
        let text = ron::ser::to_string_pretty(&serializer, pretty()).unwrap_or_else(|_| {
            // Some types can't be serialized (e.g. they hold a function). Their reflected
            // `Debug` output is still useful to a reader, so store it as a string.
            quoted(&format!("{:?}", value.as_partial_reflect()))
        });
        components.push((value.reflect_type_path().to_string(), text));
    }
    components.sort();
    not_reflected.sort();

    let mut out = String::from("(\n");
    let _ = writeln!(out, "    entity: {},", quoted(&entity.to_string()));
    out.push_str("    components: {\n");
    for (path, text) in &components {
        let _ = writeln!(out, "        {}: {},", quoted(path), indent(text, 2));
    }
    out.push_str("    },\n");
    let _ = writeln!(out, "    not_reflected: {},", to_ron(&not_reflected));
    out.push(')');
    out
}

// --- report.md ---------------------------------------------------------------------------------

/// What happened to the screenshot, for `report.md`.
pub enum ScreenshotStatus {
    Saved,
    Missing,
}

/// Builds `report.md`: everything a person or an AI agent needs to start on the bug, readable
/// without opening any other file.
pub fn report_markdown(snapshot: &Snapshot, message: &str, screenshot: ScreenshotStatus) -> String {
    let info = &snapshot.info;
    let message = message.trim();
    let title = message.lines().next().unwrap_or_default();
    let title = if title.is_empty() {
        "(no description)".to_string()
    } else if title.chars().count() > 80 {
        format!("{}...", title.chars().take(77).collect::<String>())
    } else {
        title.to_string()
    };

    let mut md = String::new();
    let _ = writeln!(md, "# Bug report: {title}\n");
    if message.is_empty() {
        md.push_str("> (The player didn't write a description.)\n\n");
    } else {
        for line in message.lines() {
            let _ = writeln!(md, "> {line}");
        }
        md.push('\n');
    }

    // --- Facts table.
    md.push_str("| | |\n|---|---|\n");
    let mut row = |key: &str, value: String| {
        let _ = writeln!(md, "| {key} | {} |", value.replace('|', "\\|"));
    };
    row(
        "Taken",
        format!(
            "{} ({:.1} s after start{})",
            snapshot.taken_at.human,
            info.uptime_secs,
            info.frame
                .map(|f| format!(", frame {f}"))
                .unwrap_or_default()
        ),
    );
    row(
        "Game version",
        format!(
            "{} {}, commit {}",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
            info.commit.as_deref().unwrap_or("unknown")
        ),
    );
    row(
        "Platform",
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    row(
        "State",
        format!(
            "`AppState::{}`{}, {}",
            info.app_state,
            info.pause_state
                .as_ref()
                .map(|p| format!(", `PauseState::{p}`"))
                .unwrap_or_default(),
            info.game_mode
        ),
    );
    match &info.run {
        Some(run) => {
            row("Seed", format!("`{}`", run.seed));
            row("Depth", format!("{} of {}", run.depth, run.total_floors));
            row(
                "Floor",
                format!(
                    "{}, biome {}",
                    run.floor_kind.as_deref().unwrap_or("unknown kind"),
                    run.biome
                        .as_deref()
                        .map_or("none".to_string(), |b| format!("`{b}`"))
                ),
            );
            row(
                "Character",
                format!(
                    "`{}`, weapon {}",
                    run.character,
                    run.weapon
                        .as_deref()
                        .map_or("none yet".to_string(), |w| format!("`{w}`"))
                ),
            );
            row("Run time", format!("{:.1} s", run.elapsed_secs));
        }
        None => row("Run", "no `RunState` yet".into()),
    }
    md.push('\n');

    // --- How to reproduce.
    md.push_str("## How to reproduce\n\n");
    match &info.run {
        Some(run) => {
            let in_run = info.app_state == format!("{:?}", AppState::InRun);
            let _ = writeln!(
                md,
                "The tower (every floor layout) depends only on the seed, so the same seed gives \
                 the same floors.\n"
            );
            if in_run {
                let _ = writeln!(md, "1. Run `SEED={} SKIP_MENU=1 cargo run`.", run.seed);
                if run.depth > 0 {
                    let _ = writeln!(
                        md,
                        "2. Descend to floor {} ({}).",
                        run.depth,
                        run.floor_kind.as_deref().unwrap_or("unknown kind")
                    );
                } else {
                    md.push_str("2. Stay on floor 0 (the hub).\n");
                }
                md.push_str("3. Do what the description above says.\n");
            } else {
                let _ = writeln!(
                    md,
                    "1. Run `SEED={} cargo run` (the bug happened in `AppState::{}`, \
                     outside a run).",
                    run.seed, info.app_state
                );
                md.push_str("2. Do what the description above says.\n");
            }
        }
        None => md.push_str("1. Run `cargo run` and do what the description above says.\n"),
    }
    md.push('\n');

    // --- Players and floor.
    md.push_str("## Players\n\n");
    if info.players.is_empty() {
        md.push_str("No `Player` entities.\n");
    }
    for p in &info.players {
        let _ = write!(md, "- `{}`", p.entity);
        if let Some(name) = &p.name {
            let _ = write!(md, " \"{name}\"");
        }
        if let Some(pos) = p.position {
            let _ = write!(md, ", position ({:.2}, {:.2}, {:.2})", pos.x, pos.y, pos.z);
        }
        if let Some(point) = p.floor_point {
            let _ = write!(md, ", floor point {point}");
        }
        if let Some((current, max)) = p.health {
            let _ = write!(md, ", health {current:.1}/{max:.1}");
        }
        md.push('\n');
    }
    md.push_str("\n## Floor grid\n\n");
    match &info.grid {
        Some(g) => {
            let _ = writeln!(
                md,
                "Depth {}: {} points ({} walkable), {} quads, {} spawns, x {:.1}..{:.1}, \
                 z {:.1}..{:.1}, height levels {}..{}.",
                g.depth,
                g.points,
                g.walkable_points,
                g.quads,
                g.spawns,
                g.min.0,
                g.max.0,
                g.min.1,
                g.max.1,
                g.heights.0,
                g.heights.1
            );
        }
        None => md.push_str("No `FloorGrid` (no floor generated yet).\n"),
    }

    // --- Files.
    md.push_str("\n## Files in this folder\n\n");
    match screenshot {
        ScreenshotStatus::Saved => {
            let _ = writeln!(md, "- `{SCREENSHOT_FILE}`: the screen when F9 was pressed.");
        }
        ScreenshotStatus::Missing => {
            let _ = writeln!(
                md,
                "- (no `{SCREENSHOT_FILE}`: no window, or the screenshot didn't arrive in time)"
            );
        }
    }
    let _ = writeln!(
        md,
        "- `{STATE_FILE}`: full game state in RON: states, the whole `RunState` (seed, plan, \
         potions, floor memory...), the floor grid size, and every component of every player \
         (via reflection)."
    );
    let _ = writeln!(md, "- `{REPORT_FILE}`: this file.");

    // --- Logs.
    md.push('\n');
    match &snapshot.logs {
        Some(lines) => {
            let _ = writeln!(
                md,
                "## Last {} log lines (up to {MAX_LOG_LINES}, oldest first)\n",
                lines.len()
            );
            md.push_str("```text\n");
            for line in lines {
                md.push_str(line);
                md.push('\n');
            }
            md.push_str("```\n");
        }
        None => {
            md.push_str(
                "## Logs\n\nNot captured: the log capture layer isn't installed. Pass \
                 `project_x::bug_report::log_capture_layer` as `LogPlugin::custom_layer` in \
                 `main.rs` (see `src/bug_report/log_capture.rs`).\n",
            );
        }
    }
    md
}
