//! Low-level file handling: where saves live, and reading/writing versioned `.ron` files.
//!
//! Every file we write looks like this (pretty-printed RON):
//!
//! ```ron
//! (
//!     version: 1,
//!     data: ( ... the actual content ... ),
//! )
//! ```
//!
//! The `version` lets a future build recognise files made by an older (or newer) build and
//! report them instead of crashing or silently misreading them.
//!
//! Nothing in here knows about Bevy: these are plain functions, easy to unit test.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Environment variable that overrides the save directory (handy for tests and demos).
pub const SAVE_DIR_ENV: &str = "PROJECT_X_SAVE_DIR";

/// Folder name used inside the OS's per-user data directory.
const APP_FOLDER: &str = "project_x";

/// Where every save file lives.
///
/// It's a resource so tests and demos can point it somewhere else: insert your own
/// `SaveDir` *before* the app starts, and the plugin keeps it (it uses `init_resource`,
/// which only inserts the default when the resource is missing).
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SaveDir(pub PathBuf);

impl Default for SaveDir {
    fn default() -> Self {
        SaveDir(default_save_dir())
    }
}

impl SaveDir {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// Picks the save directory:
/// 1. `PROJECT_X_SAVE_DIR` if set;
/// 2. the OS's usual place for per-user app data:
///    - macOS: `~/Library/Application Support/project_x`
///    - Windows: `%APPDATA%\project_x`
///    - Linux and others: `$XDG_DATA_HOME/project_x` or `~/.local/share/project_x`
/// 3. a `saves/` folder in the current directory if none of the above is known.
///
/// We read environment variables ourselves instead of adding a crate like `dirs`, since
/// `Cargo.toml` belongs to everyone; it's only a few lines.
pub fn default_save_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(SAVE_DIR_ENV) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library").join("Application Support"))
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".local").join("share")))
    };
    base.map(|b| b.join(APP_FOLDER))
        .unwrap_or_else(|| PathBuf::from("saves"))
}

/// A type that is stored as one file. `VERSION` goes into the file; bump it whenever the
/// format changes in a way old files can't be read with (and add a migration if worth it).
pub trait SaveFile: Serialize + DeserializeOwned {
    const VERSION: u32;
}

/// What went wrong reading a file. Displayed to the player/log, never a crash.
#[derive(Debug)]
pub enum LoadError {
    /// No file there. Usually not a problem (e.g. no run in progress).
    Missing,
    /// The file exists but couldn't be read (permissions, disk...).
    Io(io::Error),
    /// The file isn't valid RON, or its content doesn't match what we expect.
    Parse(String),
    /// Written by a different version of the game.
    WrongVersion { found: u32, expected: u32 },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Missing => write!(f, "file not found"),
            LoadError::Io(e) => write!(f, "could not read file: {e}"),
            LoadError::Parse(e) => write!(f, "file is damaged or from another build: {e}"),
            LoadError::WrongVersion { found, expected } if found > expected => write!(
                f,
                "file was made by a newer version of the game (format {found}, this build reads {expected})"
            ),
            LoadError::WrongVersion { found, expected } => write!(
                f,
                "file was made by an older version of the game (format {found}, this build reads {expected})"
            ),
        }
    }
}

impl std::error::Error for LoadError {}

/// What we write: the version plus a reference to the data (no copy needed).
#[derive(Serialize)]
struct EnvelopeRef<'a, T> {
    version: u32,
    data: &'a T,
}

/// What we read back.
#[derive(Deserialize)]
struct Envelope<T> {
    version: u32,
    data: T,
}

/// Only the version. Serde skips fields a struct doesn't name, so this parses any
/// envelope, whatever its `data` looks like. We read it first to give a clear
/// "wrong version" message instead of a confusing parse error.
#[derive(Deserialize)]
struct VersionOnly {
    version: u32,
}

/// Turns a value into the text of its file.
pub fn to_ron<T: SaveFile>(value: &T) -> Result<String, ron::Error> {
    let envelope = EnvelopeRef {
        version: T::VERSION,
        data: value,
    };
    ron::ser::to_string_pretty(&envelope, ron::ser::PrettyConfig::default())
}

/// Parses the text of a file, checking the version first.
pub fn from_ron<T: SaveFile>(text: &str) -> Result<T, LoadError> {
    let header: VersionOnly =
        ron::from_str(text).map_err(|e| LoadError::Parse(e.to_string()))?;
    if header.version != T::VERSION {
        return Err(LoadError::WrongVersion {
            found: header.version,
            expected: T::VERSION,
        });
    }
    let envelope: Envelope<T> = ron::from_str(text).map_err(|e| LoadError::Parse(e.to_string()))?;
    debug_assert_eq!(envelope.version, T::VERSION);
    Ok(envelope.data)
}

/// Reads and parses a file.
pub fn read<T: SaveFile>(path: &Path) -> Result<T, LoadError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(LoadError::Missing),
        Err(e) => return Err(LoadError::Io(e)),
    };
    from_ron(&text)
}

/// Reads a file that may legitimately be absent: `Ok(None)` if there is no file.
pub fn read_optional<T: SaveFile>(path: &Path) -> Result<Option<T>, LoadError> {
    match read(path) {
        Ok(value) => Ok(Some(value)),
        Err(LoadError::Missing) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes a file *atomically*: first to `name.tmp`, then renamed over the real file.
///
/// A rename replaces the old file in one step, so if the game crashes or the power goes out
/// mid-save, you keep either the old file or the new one, never half of each.
pub fn write<T: SaveFile>(path: &Path, value: &T) -> io::Result<()> {
    let text = to_ron(value).map_err(io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ron.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// Deletes a file; a file that is already gone is fine.
pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Moves an unreadable file out of the way (`name.ron` -> `name.ron.broken`), so the next save
/// doesn't overwrite it and the player (or a developer) can still look at it.
/// Returns the new path.
pub fn quarantine(path: &Path) -> io::Result<PathBuf> {
    let mut broken = path.as_os_str().to_owned();
    broken.push(".broken");
    let broken = PathBuf::from(broken);
    fs::rename(path, &broken)?;
    Ok(broken)
}

/// A unique, empty folder under the system temp dir, for tests. Deleted by `TempDir::drop`.
#[cfg(test)]
pub(crate) struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(label: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "project_x_{label}_{}_{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Thing {
        name: String,
        count: u32,
    }

    impl SaveFile for Thing {
        const VERSION: u32 = 3;
    }

    #[test]
    fn round_trip_through_disk() {
        let dir = TempDir::new("files_round_trip");
        let path = dir.0.join("nested").join("thing.ron");
        let thing = Thing {
            name: "lantern".into(),
            count: 2,
        };
        write(&path, &thing).unwrap();
        assert_eq!(read::<Thing>(&path).unwrap(), thing);
        // The temporary file was renamed away.
        assert!(!path.with_extension("ron.tmp").exists());
    }

    #[test]
    fn file_contains_version() {
        let text = to_ron(&Thing {
            name: "x".into(),
            count: 0,
        })
        .unwrap();
        assert!(text.contains("version: 3"), "{text}");
    }

    #[test]
    fn wrong_version_is_reported() {
        let text = "(version: 99, data: (name: \"x\", count: 1))";
        match from_ron::<Thing>(text) {
            Err(LoadError::WrongVersion {
                found: 99,
                expected: 3,
            }) => {}
            other => panic!("expected a version error, got {other:?}"),
        }
    }

    #[test]
    fn garbage_is_reported() {
        assert!(matches!(
            from_ron::<Thing>("this is not ron"),
            Err(LoadError::Parse(_))
        ));
        // Right version, wrong shape.
        assert!(matches!(
            from_ron::<Thing>("(version: 3, data: (colour: 1))"),
            Err(LoadError::Parse(_))
        ));
    }

    #[test]
    fn missing_and_quarantine() {
        let dir = TempDir::new("files_missing");
        let path = dir.0.join("gone.ron");
        assert!(matches!(read::<Thing>(&path), Err(LoadError::Missing)));
        assert!(read_optional::<Thing>(&path).unwrap().is_none());
        remove(&path).unwrap(); // removing a missing file is fine

        fs::write(&path, "junk").unwrap();
        let broken = quarantine(&path).unwrap();
        assert!(!path.exists());
        assert!(broken.ends_with("gone.ron.broken"));
    }
}
