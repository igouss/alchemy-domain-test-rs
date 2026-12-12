//! The checks that tie a text to the tests that pin it: a claim of a guide, tagged with the test
//! that pins it, and each upstream case that does not pass on the wasm runtime, traced to the
//! Rust tests that pin it or to what is not ported.

use crate::process::{command, read};
use crate::rules::{Found, has_extension, manifest};
use crate::{Fallible, root, state_dir};
use std::collections::BTreeSet;
use std::time::SystemTime;
use toml_edit::{DocumentMut, Item, Table};

/// Each test this gate run's `cargo test` listed, as its binary's name, the file the binary is
/// built from (relative to its package) and the test's path in it. The binary's name is its
/// executable's, a crate's name with `_` for `-`.
pub(crate) struct Listed {
    tests: BTreeSet<(String, String, String)>,
    /// The workspace's members, the root's package last, as `(directory, crate name)`.
    packages: Vec<(String, String)>,
}

impl Listed {
    /// The tests in the `test` check's log, which this run wrote: one older than `start` is
    /// another run's, and fails the check.
    pub(crate) fn read(start: SystemTime) -> Fallible<Listed> {
        let path = state_dir()?.join("logs/test.log");
        if std::fs::metadata(&path)?.modified()? < start {
            return Err(format!("{} is older than this run", path.display()).into());
        }
        let log = std::fs::read_to_string(path)?;
        let mut tests = BTreeSet::new();
        let mut binary: Option<(String, String)> = None;
        for line in log.lines().map(str::trim) {
            if let Some(running) = line.strip_prefix("Running ") {
                let running = running.strip_prefix("unittests ").unwrap_or(running);
                let (file, exe) =
                    running.split_once(" (").ok_or("a Running line names no binary")?;
                let exe = exe.trim_end_matches(')').rsplit('/').next().unwrap_or(exe);
                let name = exe.rsplit_once('-').map_or(exe, |(name, _)| name);
                binary = Some((name.to_string(), file.to_string()));
            } else if line.starts_with("Doc-tests ") {
                binary = None;
            } else if let (Some((name, file)), Some(test)) = (&binary, line.strip_prefix("test "))
                && let Some((path, _)) = test.split_once(" ... ")
            {
                let path = path.trim_end_matches(" - should panic");
                tests.insert((name.clone(), file.clone(), path.to_string()));
            }
        }
        Ok(Listed { tests, packages: packages()? })
    }

    /// What is wrong with `reference` (`file.rs::module::name`, the file from the root), if it
    /// names no test the log lists.
    fn problem(&self, reference: &str) -> Fallible<Option<String>> {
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
/// each is a test `cargo test` listed. And how many tags there are.
pub(crate) fn claims(files: &[String], start: SystemTime) -> Fallible<(Found, usize)> {
    const TAG: &str = "<!-- test: ";
    let listed = Listed::read(start)?;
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

/// The tables of `conformance/traced/` hold each case of an upstream file `conformance/suites.mjs`
/// lists that does not pass on the wasm runtime in this run's results, and nothing else, once: each with the Rust tests that pin it,
/// each one listed, or a phrase of `docs/what-is-not-ported.md` saying why it is not ported, or both.
/// And how many cases there are.
pub(crate) fn upstream(files: &[String], start: SystemTime) -> Fallible<(Found, usize)> {
    let listed = Listed::read(start)?;
    let mut untraced = command("node")?;
    untraced.args(["conformance/scripts/count-wasm.mjs", "conformance/results", "--untraced"]);
    let wanted: BTreeSet<(String, String)> = cases(&read(untraced)?.parse::<DocumentMut>()?)?;
    let not_ported = std::fs::read_to_string(root()?.join("docs/what-is-not-ported.md"))?;
    let not_ported = not_ported.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut found = Found::new();
    let mut traced = BTreeSet::new();
    let tables =
        files.iter().filter(|f| f.starts_with("conformance/traced/") && has_extension(f, "toml"));
    for table in tables {
        let doc = std::fs::read_to_string(root()?.join(table))?.parse::<DocumentMut>()?;
        let file =
            doc.get("file").and_then(Item::as_str).ok_or_else(|| format!("{table}: no file"))?;
        for row in
            doc.get("case").and_then(Item::as_array_of_tables).iter().flat_map(|rows| rows.iter())
        {
            let case = (file.to_string(), text(row, "name", table)?);
            let shown = format!("{table}: {:?}", case.1);
            if !wanted.contains(&case) {
                found.push(format!("{shown}: not a case that fails to pass on the wasm runtime"));
            }
            if !traced.insert(case) {
                found.push(format!("{shown}: traced twice"));
            }
            let tests = row.get("tests").and_then(Item::as_array);
            let phrase = row.get("not_ported").and_then(Item::as_str);
            if tests.is_none_or(toml_edit::Array::is_empty) && phrase.is_none() {
                found.push(format!("{shown}: no tests and no not_ported"));
            }
            for test in tests.iter().flat_map(|tests| tests.iter()) {
                let test =
                    test.as_str().ok_or_else(|| format!("{shown}: a test that is not a string"))?;
                if let Some(problem) = listed.problem(test)? {
                    found.push(format!("{shown}: {problem}"));
                }
            }
            if let Some(phrase) = phrase.filter(|phrase| !not_ported.contains(phrase)) {
                found.push(format!("{shown}: docs/what-is-not-ported.md does not say {phrase:?}"));
            }
        }
    }
    for (file, name) in wanted.difference(&traced) {
        found.push(format!("{file}: {name:?} is traced in no table of conformance/traced/"));
    }
    Ok((found, wanted.len()))
}

/// The `[[case]]` rows of `doc`, each a `file` and a `name`.
fn cases(doc: &DocumentMut) -> Fallible<BTreeSet<(String, String)>> {
    let rows = doc.get("case").and_then(Item::as_array_of_tables);
    let mut cases = BTreeSet::new();
    for row in rows.iter().flat_map(|rows| rows.iter()) {
        cases.insert((text(row, "file", "count-wasm.mjs")?, text(row, "name", "count-wasm.mjs")?));
    }
    Ok(cases)
}

fn text(row: &Table, key: &str, source: &str) -> Fallible<String> {
    let value = row.get(key).and_then(Item::as_str);
    Ok(value.ok_or_else(|| format!("{source}: a case with no {key}"))?.to_string())
}
