//! The bug report module's public face: its system set.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

/// All bug report systems, in case another plugin (or a demo) needs to run before or after them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct BugReportSystems;
