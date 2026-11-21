//! Keeps the last few hundred log lines in memory so bug reports can include them.
//!
//! ## How Bevy logging works
//! `info!`, `warn!`... are macros from the `tracing` crate. Every call creates an *event* that is
//! handed to the global *subscriber*, which Bevy's `LogPlugin` builds out of *layers*: one layer
//! filters (`RUST_LOG` / `LogPlugin::filter`), another prints to the terminal, and so on.
//! `LogPlugin::custom_layer` lets us add one more layer of our own. Ours, [`CaptureLayer`], formats
//! each event into a line and pushes it into a ring buffer ([`LogBuffer`]) that the bug report
//! reads when F9 is pressed.
//!
//! The subscriber is installed once, when `LogPlugin` is built (inside `DefaultPlugins`), and can't
//! be changed later. That's why the layer has to be passed in `main.rs`:
//!
//! ```ignore
//! App::new().add_plugins(DefaultPlugins.set(LogPlugin {
//!     custom_layer: project_x::bug_report::log_capture_layer,
//!     ..default()
//! }))
//! ```
//!
//! Without it, reports still work but say that no logs were captured.
//!
//! Bevy's own example (`examples/app/log_layers_ecs.rs`) sends events through a channel into ECS
//! messages. We only need "the last N lines" on demand, so a shared, locked buffer is simpler.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use bevy::log::BoxedLayer;
use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Subscriber};
use bevy::log::tracing_subscriber::Layer;
use bevy::log::tracing_subscriber::layer::Context;
use bevy::prelude::*;

/// How many log lines a bug report keeps.
pub const MAX_LOG_LINES: usize = 200;

/// The most recent log lines, oldest first.
///
/// It's an `Arc<Mutex<...>>` because it's shared between two owners: the log layer (called from
/// whatever thread logs something) and this resource (read by the bug report). `Arc` = shared
/// ownership across threads, `Mutex` = only one of them touches the lines at a time. Cloning a
/// `LogBuffer` clones the `Arc` (another handle to the same lines), not the lines themselves.
///
/// The resource only exists when [`log_capture_layer`] was installed.
#[derive(Resource, Clone, Default)]
pub struct LogBuffer(Arc<Mutex<VecDeque<String>>>);

impl LogBuffer {
    /// Adds a line, dropping the oldest one when the buffer is full.
    pub fn push(&self, line: String) {
        let mut lines = self.lock();
        if lines.len() >= MAX_LOG_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    /// A copy of the current lines, oldest first.
    pub fn lines(&self) -> Vec<String> {
        self.lock().iter().cloned().collect()
    }

    /// Locks the buffer. A mutex is "poisoned" when a thread panicked while holding it; the lines
    /// are still fine (a `VecDeque` of strings can't be half-updated in a harmful way), so we
    /// keep using them instead of panicking too. Logging must never crash the game.
    fn lock(&self) -> MutexGuard<'_, VecDeque<String>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Pass this to `LogPlugin::custom_layer` (see the module docs) to capture logs for bug reports.
///
/// Bevy calls it once while building `LogPlugin`. It inserts the [`LogBuffer`] resource and
/// returns the layer that fills it.
pub fn log_capture_layer(app: &mut App) -> Option<BoxedLayer> {
    let buffer = LogBuffer::default();
    app.insert_resource(buffer.clone());
    Some(
        CaptureLayer {
            buffer,
            started: Instant::now(),
        }
        .boxed(),
    )
}

/// A `tracing` layer that writes every log event (that passed the log filter) into a [`LogBuffer`].
struct CaptureLayer {
    buffer: LogBuffer,
    /// Lines are stamped with the time since startup, like a stopwatch.
    started: Instant,
}

impl<S: Subscriber> Layer<S> for CaptureLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        // `tracing` events don't hand out their message as a string; instead we pass a "visitor"
        // that gets called once per field (`message`, plus any `key = value` fields).
        let mut fields = FieldsToString::default();
        event.record(&mut fields);

        let meta = event.metadata();
        // Lines from crates that use the older `log` crate arrive with target "log"; their real
        // target is in a `log.target` field.
        let target = fields.log_target.take();
        let target = target.as_deref().unwrap_or(meta.target());
        let line = format_line(
            self.started.elapsed().as_secs_f64(),
            &meta.level().to_string(),
            target,
            &fields.finish(),
        );
        self.buffer.push(line);
    }
}

/// `[  12.345s  WARN project_x::core::sanity] broken transform on ...`
fn format_line(secs: f64, level: &str, target: &str, text: &str) -> String {
    format!("[{secs:>9.3}s {level:>5} {target}] {text}")
}

/// Collects an event's fields into `message key=value key=value`.
#[derive(Default)]
struct FieldsToString {
    message: String,
    extra: String,
    /// The `log.target` field of events bridged from the `log` crate.
    log_target: Option<String>,
}

impl FieldsToString {
    fn finish(self) -> String {
        self.message + &self.extra
    }
}

impl Visit for FieldsToString {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "log.target" {
            self.log_target = Some(value.to_string());
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name().starts_with("log.") {
            // `log.module_path`, `log.file`, `log.line`: bookkeeping from the `log` bridge.
            return;
        }
        if field.name() == "message" {
            // The message is a `fmt::Arguments`, whose `Debug` prints the plain text.
            self.message = format!("{value:?}");
        } else {
            // Writing to a `String` can't fail, so ignoring the `Result` is fine.
            let _ = write!(self.extra, " {}={value:?}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_keeps_only_the_newest_lines() {
        let buffer = LogBuffer::default();
        for i in 0..MAX_LOG_LINES + 5 {
            buffer.push(format!("line {i}"));
        }
        let lines = buffer.lines();
        assert_eq!(lines.len(), MAX_LOG_LINES);
        assert_eq!(lines[0], "line 5");
        assert_eq!(
            lines.last().unwrap(),
            &format!("line {}", MAX_LOG_LINES + 4)
        );
    }

    #[test]
    fn lines_are_formatted_with_time_level_and_target() {
        assert_eq!(
            format_line(12.3456, "WARN", "project_x::core::sanity", "oops"),
            "[   12.346s  WARN project_x::core::sanity] oops"
        );
    }

    #[test]
    fn layer_captures_events() {
        use bevy::log::tracing;
        use bevy::log::tracing_subscriber::layer::SubscriberExt;

        let buffer = LogBuffer::default();
        let layer = CaptureLayer {
            buffer: buffer.clone(),
            started: Instant::now(),
        };
        // `with_default` installs the subscriber only for this closure (and this thread), so the
        // test doesn't interfere with other tests or a global logger.
        let subscriber = bevy::log::tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(depth = 3, "something odd");
        });

        let lines = buffer.lines();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("WARN"), "{}", lines[0]);
        assert!(lines[0].ends_with("something odd depth=3"), "{}", lines[0]);
    }
}
