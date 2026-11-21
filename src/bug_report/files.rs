//! Disk side of bug reports: timestamps, the report folder and its files.
//!
//! Plain `std` code with no Bevy systems, so it's easy to test.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Folder (relative to the working directory) where reports are saved. `cargo run` runs from the
/// repository root, so this is `<repo>/bug_reports/`.
pub const REPORTS_DIR: &str = "bug_reports";

pub const SCREENSHOT_FILE: &str = "screenshot.png";
pub const STATE_FILE: &str = "state.ron";
pub const REPORT_FILE: &str = "report.md";

/// When a report was taken, in UTC (the standard library has no time zones).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timestamp {
    /// Safe for folder names on every OS: `2026-11-21_14-03-07`.
    pub folder: String,
    /// For people: `2026-11-21 14:03:07 UTC`.
    pub human: String,
}

impl Timestamp {
    pub fn from_system_time(time: SystemTime) -> Self {
        // A clock before 1970 is a broken clock; fall back to the epoch rather than failing.
        let secs = time
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let (year, month, day) = civil_from_days((secs / 86_400) as i64);
        let rem = secs % 86_400;
        let (h, m, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
        Self {
            folder: format!("{year:04}-{month:02}-{day:02}_{h:02}-{m:02}-{s:02}"),
            human: format!("{year:04}-{month:02}-{day:02} {h:02}:{m:02}:{s:02} UTC"),
        }
    }
}

/// Converts days since 1970-01-01 into (year, month, day).
///
/// Howard Hinnant's well-known `civil_from_days` algorithm. It counts in 400-year "eras"
/// (which repeat exactly in the Gregorian calendar) and starts years in March, so the leap day
/// is the last day of the year and needs no special case.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468; // shift the epoch to 0000-03-01
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097); // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153; // 0 = March ... 11 = February
    let day = (day_of_year - (153 * month_from_march + 2) / 5 + 1) as u32;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Creates a new, empty report folder `<root>/<name>` (or `<name>_2`, `<name>_3`... if two
/// reports are taken in the same second) and returns its path.
///
/// `create_dir` (not `create_dir_all`) fails if the folder already exists, so we never reuse
/// someone else's folder, even if two reports race.
pub fn create_report_dir(root: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    for attempt in 1..100 {
        let folder = if attempt == 1 {
            root.join(name)
        } else {
            root.join(format!("{name}_{attempt}"))
        };
        match fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("too many reports named {name}"),
    ))
}

/// Writes `report.md` and `state.ron` into an existing report folder.
pub fn write_report_files(folder: &Path, report_md: &str, state_ron: &str) -> io::Result<()> {
    fs::write(folder.join(STATE_FILE), state_ron)?;
    fs::write(folder.join(REPORT_FILE), report_md)
}

/// Deletes a cancelled report folder.
///
/// Careful on purpose: it only removes the files *we* put there, then the folder itself with
/// `remove_dir`, which refuses to delete a folder that still has something in it. So a bug
/// here can never wipe anything else.
pub fn remove_cancelled_report(folder: &Path) -> io::Result<()> {
    for file in [SCREENSHOT_FILE, STATE_FILE, REPORT_FILE] {
        match fs::remove_file(folder.join(file)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    fs::remove_dir(folder)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_are_utc_dates() {
        let epoch = Timestamp::from_system_time(UNIX_EPOCH);
        assert_eq!(epoch.folder, "1970-01-01_00-00-00");

        let t = Timestamp::from_system_time(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        assert_eq!(t.folder, "2023-11-14_22-13-20");
        assert_eq!(t.human, "2023-11-14 22:13:20 UTC");

        // A leap day.
        let leap = Timestamp::from_system_time(UNIX_EPOCH + Duration::from_secs(1_709_164_800));
        assert_eq!(leap.folder, "2024-02-29_00-00-00");
    }

    /// A fresh, empty folder for one test (inside `target/`, so it's ignored by git).
    pub(crate) fn temp_root(test: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("bug_report_tests")
            .join(test);
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn report_folders_are_unique_and_cancel_cleans_up() {
        let root = temp_root("unique");
        let a = create_report_dir(&root, "same").unwrap();
        let b = create_report_dir(&root, "same").unwrap();
        assert_ne!(a, b);
        assert!(b.ends_with("same_2"));

        write_report_files(&a, "# report", "()").unwrap();
        assert!(a.join(REPORT_FILE).exists());
        remove_cancelled_report(&a).unwrap();
        assert!(!a.exists());

        // Unknown files are never deleted: the folder stays.
        fs::write(b.join("notes.txt"), "mine").unwrap();
        assert!(remove_cancelled_report(&b).is_err());
        assert!(b.join("notes.txt").exists());
    }
}
