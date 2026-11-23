//! Checks the module boundary rule from `CLAUDE.md` ("Module APIs"): code in one module may use
//! another module only through its `api.rs` (`crate::combat::api::...`), or its plugin
//! (`crate::combat::CombatPlugin`, for tests). `core` uses no module at all.
//!
//! This is a plain text scan of the source files, not a compiler feature, so it also asks for
//! one `use` per module path (`use crate::{a::X, b::Y};` would hide the paths from it).

use std::fs;
use std::path::{Path, PathBuf};

/// Every folder in `src/` that is a module (everything except `core` and `content`).
fn modules() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir("src")
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry
                .file_type()
                .ok()?
                .is_dir()
                .then(|| entry.file_name().into_string().ok())?
        })
        .filter(|name| name != "core" && name != "content")
        .collect();
    names.sort();
    names
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    files
}

/// The text of `line` without its `//` comment (doc comments may name other modules freely).
fn code_part(line: &str) -> &str {
    line.find("//").map_or(line, |i| &line[..i])
}

/// The problems in one file of the folder `owner` (a module name, `core` or `content`).
fn problems_in(path: &Path, owner: &str, modules: &[String]) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    let mut problems = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let code = code_part(line);
        let place = format!("{}:{}", path.display(), number + 1);
        if code.contains("crate::{") {
            problems.push(format!(
                "{place}: write one `use` per module path, not `crate::{{...}}`"
            ));
        }
        for module in modules {
            if module == owner {
                continue;
            }
            let prefix = format!("crate::{module}::");
            for (start, _) in code.match_indices(&prefix) {
                let rest = &code[start + prefix.len()..];
                let next: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let allowed = owner != "core" && (next == "api" || next.ends_with("Plugin"));
                if !allowed {
                    problems.push(format!(
                        "{place}: `{prefix}{next}`: use `{prefix}api::...` instead (or add it to that module's api.rs)"
                    ));
                }
            }
        }
    }
    problems
}

#[test]
fn modules_only_use_each_others_api() {
    let modules = modules();
    let mut problems = Vec::new();
    for owner in modules
        .iter()
        .map(String::as_str)
        .chain(["core", "content"])
    {
        for file in rust_files(&Path::new("src").join(owner)) {
            problems.extend(problems_in(&file, owner, &modules));
        }
    }
    assert!(
        problems.is_empty(),
        "module boundary problems:\n{}",
        problems.join("\n")
    );
}
