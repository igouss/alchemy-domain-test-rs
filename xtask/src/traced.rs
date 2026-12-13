//! The tests `cargo test` listed, and the `claims` check: a claim of a guide, tagged with the
//! test that pins it.

use crate::docs::joined;
use crate::gates::test_runs;
use crate::process::logs;
use crate::rules::{Found, has_extension, manifest};
use crate::{Fallible, root};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::SystemTime;
use toml_edit::Item;

/// Each test that this gate run's runs of `cargo test` listed, as its binary's name, the file the binary is
/// built from (relative to its package) and the test's path in it. The binary's name is its
/// executable's, a crate's name with `_` for `-`.
pub(crate) struct Listed {
    tests: BTreeSet<(String, String, String)>,
    /// Each doctest it ran, as the file it is in, the item whose doc holds it, and whether it is
    /// a `compile_fail` one.
    doctests: BTreeSet<(String, String, bool)>,
    /// Each doctest it ran, as the file its block is written in, from the root, and the block's
    /// line there: an included markdown file's, not the item's.
    blocks: BTreeSet<(String, usize)>,
    /// The workspace's members, the root's package last, as `(directory, crate name)`.
    packages: Vec<(String, String)>,
}

impl Listed {
    /// The tests in the logs of the `test` checks, one per run of `cargo test`, which this run wrote:
    /// one older than `start` is another run's, and fails the check.
    pub(crate) fn read(start: SystemTime) -> Fallible<Listed> {
        let (tests, doctests, blocks) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let mut listed = Listed { tests, doctests, blocks, packages: packages()? };
        for tests in test_runs() {
            let path = logs()?.join(format!("{}.log", tests.check));
            if std::fs::metadata(&path)?.modified()? < start {
                return Err(format!("{} is older than this run", path.display()).into());
            }
            listed.add(&std::fs::read_to_string(path)?)?;
        }
        Ok(listed)
    }

    /// The tests and the doctests a log of `cargo test` lists.
    fn add(&mut self, log: &str) -> Fallible<()> {
        let mut binary: Option<(String, String)> = None;
        let mut in_doctests = false;
        for line in log.lines().map(str::trim) {
            if let Some(running) = line.strip_prefix("Running ") {
                let running = running.strip_prefix("unittests ").unwrap_or(running);
                let (file, exe) =
                    running.split_once(" (").ok_or("a Running line names no binary")?;
                let exe = exe.trim_end_matches(')').rsplit('/').next().unwrap_or(exe);
                let name = exe.rsplit_once('-').map_or(exe, |(name, _)| name);
                binary = Some((name.to_string(), file.to_string()));
                in_doctests = false;
            } else if line.starts_with("Doc-tests ") {
                binary = None;
                in_doctests = true;
            } else if in_doctests
                && let Some(test) = line.strip_prefix("test ")
                && let Some((name, _)) = test.split_once(" ... ")
                && let Some((file, item)) = name.split_once(" - ")
                && let Some((path, kind)) = (item.split_once(" (line "))
                    .or_else(|| item.strip_prefix("(line ").map(|kind| ("", kind)))
            {
                let compile_fail = kind.ends_with(") - compile fail");
                self.doctests.insert((file.to_string(), path.to_string(), compile_fail));
                let (line, _) =
                    kind.split_once(')').ok_or("a doctest's line that is never closed")?;
                self.blocks.insert((joined(Path::new(""), file), line.parse()?));
            } else if let (Some((name, file)), Some(test)) = (&binary, line.strip_prefix("test "))
                && let Some((path, _)) = test.split_once(" ... ")
            {
                let path = path.trim_end_matches(" - should panic");
                self.tests.insert((name.clone(), file.clone(), path.to_string()));
            }
        }
        Ok(())
    }

    /// Whether a doctest of the block at `line` of `file` (from the root) ran.
    pub(crate) fn ran_block(&self, file: &str, line: usize) -> bool {
        self.blocks.contains(&(file.to_string(), line))
    }

    /// What is wrong with `reference` (`file.rs::module::name`, the file from the root), if it
    /// names no test the logs list. A doctest is named as rustdoc names it, but for its line:
    /// `file.rs - module::Item`, and `(compile fail)` after it for a `compile_fail` one.
    pub(crate) fn problem(&self, reference: &str) -> Fallible<Option<String>> {
        if let Some((file, item)) = reference.split_once(" - ") {
            let (path, compile_fail) = match item.strip_suffix(" (compile fail)") {
                Some(path) => (path, true),
                None => (item, false),
            };
            let listed =
                self.doctests.contains(&(file.to_string(), path.to_string(), compile_fail));
            return Ok((!listed).then(|| format!("{reference}: cargo test ran no such doctest")));
        }
        let Some((file, items)) = reference.split_once(".rs::") else {
            return Ok(Some(format!("{reference}: not a file.rs::path::to::test")));
        };
        let file = format!("{file}.rs");
        if !root()?.join(&file).is_file() {
            return Ok(Some(format!("{reference}: no file {file}")));
        }
        let (dir, krate) = (self.packages.iter())
            .find(|(dir, _)| dir.is_empty() || file.starts_with(&format!("{dir}/")))
            .ok_or("the workspace has no root package")?;
        let in_package = file.strip_prefix(&format!("{dir}/")).unwrap_or(&file);
        let parts: Vec<&str> = in_package.split('/').collect();
        let (binary, built_from, modules) = match parts.as_slice() {
            ["tests", alone] => (alone.trim_end_matches(".rs"), in_package.to_string(), &[][..]),
            ["tests", dir, modules @ ..] => (*dir, format!("tests/{dir}/main.rs"), modules),
            ["src", modules @ ..] if root()?.join(dir).join("src/lib.rs").is_file() => {
                (krate.as_str(), "src/lib.rs".to_string(), modules)
            }
            ["src", modules @ ..] => (krate.as_str(), "src/main.rs".to_string(), modules),
            _ => return Ok(Some(format!("{reference}: not in a package's src/ or tests/"))),
        };
        let mut path: Vec<&str> = modules.iter().map(|m| m.trim_end_matches(".rs")).collect();
        if matches!(path.last(), Some(&("mod" | "main" | "lib"))) {
            path.pop();
        }
        path.extend(items.split("::"));
        let key = (binary.replace('-', "_"), built_from, path.join("::"));
        Ok((!self.tests.contains(&key))
            .then(|| format!("{reference}: cargo test listed no such test")))
    }
}

/// The workspace's members and the root, each with the name its crate builds under.
fn packages() -> Fallible<Vec<(String, String)>> {
    let workspace = manifest("Cargo.toml")?;
    let members =
        workspace.get("workspace").and_then(|w| w.get("members")).and_then(Item::as_array);
    let mut dirs: Vec<String> = members
        .iter()
        .flat_map(|m| m.iter())
        .filter_map(|m| m.as_str().map(String::from))
        .collect();
    dirs.sort_by_key(|dir| std::cmp::Reverse(dir.len()));
    dirs.push(String::new());
    let mut packages = Vec::new();
    for dir in dirs {
        let path =
            if dir.is_empty() { "Cargo.toml".to_string() } else { format!("{dir}/Cargo.toml") };
        let package = manifest(&path)?;
        let lib = package.get("lib").and_then(|lib| lib.get("name")).and_then(Item::as_str);
        let name = lib
            .or_else(|| package.get("package").and_then(|p| p.get("name")).and_then(Item::as_str));
        let name = name.ok_or_else(|| format!("{path}: no package name"))?;
        packages.push((dir, name.to_string()));
    }
    Ok(packages)
}

/// The test a guide's claim is tagged with, `<!-- test: file.rs::path -->`, in every markdown file:
/// each is a test the runs of `cargo test` `listed`. And how many tags there are.
pub(crate) fn claims(files: &[String], listed: &Listed) -> Fallible<(Found, usize)> {
    const TAG: &str = "<!-- test: ";
    let mut found = Found::new();
    let mut tags = 0;
    for file in files.iter().filter(|file| has_extension(file, "md")) {
        let text = std::fs::read_to_string(root()?.join(file))?;
        for (at, _) in text.match_indices(TAG) {
            tags += 1;
            let after = text.get(at + TAG.len()..).unwrap_or_default();
            let Some((reference, _)) = after.split_once(" -->") else {
                found.push(format!("{file}: a test tag that is never closed"));
                continue;
            };
            if let Some(problem) = listed.problem(reference.trim())? {
                found.push(format!("{file}: {problem}"));
            }
        }
    }
    Ok((found, tags))
}
