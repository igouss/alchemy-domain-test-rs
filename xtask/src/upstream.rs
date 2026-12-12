//! The `traced` check: every test case of the upstream files in scope, at the commit
//! `conformance/upstream.toml` pins, is in one state. It passes on the wasm runtime in this run's
//! conformance results; or a row of `conformance/traced/` traces it to the Rust tests that pin
//! it, to a phrase of `docs/what-is-not-ported.md`, or both; or its whole file is not ported.

use crate::cases::{self, Read};
use crate::process::{command, read};
use crate::rules::{Found, has_extension};
use crate::traced::Listed;
use crate::tree::git;
use crate::{Fallible, root};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;
use toml_edit::{DocumentMut, Item, Table};

/// How many cases there are, and in each state.
#[derive(Default)]
pub(crate) struct Counts {
    cases: usize,
    on_wasm: usize,
    /// Rows that name only tests, only a phrase of what is not ported, or both.
    tests: usize,
    not_ported: usize,
    both: usize,
    whole_files: usize,
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Counts { cases, on_wasm, tests, not_ported, both, whole_files } = self;
        write!(
            f,
            "cases={cases} (on wasm {on_wasm}; traced to tests {tests}, to what is not ported \
             {not_ported}, to both {both}), files not ported whole={whole_files}"
        )
    }
}

/// What `conformance/upstream.toml` says.
struct Scope {
    commit: String,
    globs: Vec<String>,
    /// Each glob of files not ported whole, with the phrase that says why.
    not_ported: Vec<(String, String)>,
}

/// The cases of the upstream files the conformance run executed, each with whether it passed on
/// the wasm runtime, and the checkout it read them from.
struct Run {
    repo: String,
    cases: BTreeMap<String, Vec<(String, bool)>>,
}

/// Runs the check over this run's results and `cargo test`'s log; returns what it found and
/// how many cases are in each state.
pub(crate) fn traced(files: &[String], start: SystemTime) -> Fallible<(Found, Counts)> {
    let listed = Listed::read(start)?;
    let scope = scope()?;
    let run = run()?;
    let mut found = Found::new();
    pinned(&run.repo, &scope.commit, &mut found)?;
    let in_scope = in_scope(&run.repo, &scope)?;
    for glob in scope.globs.iter().filter(|glob| !in_scope.iter().any(|file| matches(glob, file))) {
        found.push(format!("upstream.toml: scope {glob} matches no file"));
    }
    let not_ported = phrases()?;
    let mut whole: BTreeMap<&str, &str> = BTreeMap::new();
    for (glob, phrase) in &scope.not_ported {
        let matched: Vec<&String> = in_scope.iter().filter(|file| matches(glob, file)).collect();
        if matched.is_empty() {
            found.push(format!("upstream.toml: not_ported {glob} matches no file in scope"));
        }
        if !not_ported.contains(phrase.as_str()) {
            found
                .push(format!("upstream.toml: docs/what-is-not-ported.md does not say {phrase:?}"));
        }
        for file in matched {
            if whole.insert(file, phrase).is_some() {
                found.push(format!("upstream.toml: {file} is not ported by two globs"));
            }
        }
    }
    for file in run.cases.keys().filter(|file| !in_scope.contains(*file)) {
        found.push(format!("{file}: run by conformance, and not in scope"));
    }
    let mut cases: BTreeMap<(String, String), bool> = BTreeMap::new();
    for file in &in_scope {
        if whole.contains_key(file.as_str()) {
            let ported = run.cases.get(file).is_some_and(|cases| cases.iter().any(|(_, on)| *on));
            if ported {
                found.push(format!("{file}: not ported whole, and a case of it passes on wasm"));
            }
            continue;
        }
        let read_here = cases::read(&show(&run.repo, &scope.commit, file)?);
        let named = if let Some(ran) = run.cases.get(file) {
            let mut ran_names: Vec<&String> = ran.iter().map(|(name, _)| name).collect();
            let mut read_names: Vec<&String> = read_here.cases.iter().collect();
            ran_names.sort();
            read_names.sort();
            if read_here.problems.is_empty() && read_names != ran_names {
                found.push(format!("{file}: the cases read from its text are not the run's"));
            }
            ran.clone()
        } else {
            problems_of(&run.repo, &scope.commit, file, &read_here, &mut found)?;
            read_here.cases.into_iter().map(|name| (name, false)).collect()
        };
        for (name, on_wasm) in named {
            if cases.insert((file.clone(), name.clone()), on_wasm).is_some() {
                found.push(format!("{file}: two cases are named {name:?}"));
            }
        }
    }
    let mut counts = Counts {
        cases: cases.len(),
        on_wasm: cases.values().filter(|on_wasm| **on_wasm).count(),
        whole_files: whole.len(),
        ..Counts::default()
    };
    rows(files, &listed, &cases, &whole, &not_ported, &mut found, &mut counts)?;
    Ok((found, counts))
}

/// What keeps the cases of `file`, read from its text, from being all its cases.
fn problems_of(
    repo: &str,
    commit: &str,
    file: &str,
    read_here: &Read,
    found: &mut Found,
) -> Fallible<()> {
    for problem in &read_here.problems {
        found.push(format!("{file}: {problem}"));
    }
    if read_here.cases.is_empty() {
        found.push(format!("{file}: no test call read"));
    }
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    for import in &read_here.imports {
        let path = crate::docs::joined(dir, import);
        let candidates = [path.clone(), format!("{path}.ts"), format!("{path}/index.ts")];
        for candidate in candidates {
            let Some(text) = show_if_present(repo, commit, &candidate)? else { continue };
            let imported = cases::read(&text);
            if !imported.cases.is_empty() || !imported.problems.is_empty() {
                found.push(format!("{file}: imports {candidate}, which declares tests"));
            }
            break;
        }
    }
    Ok(())
}

/// Each row of `conformance/traced/`, against the cases.
fn rows(
    files: &[String],
    listed: &Listed,
    cases: &BTreeMap<(String, String), bool>,
    whole: &BTreeMap<&str, &str>,
    not_ported: &str,
    found: &mut Found,
    counts: &mut Counts,
) -> Fallible<()> {
    let mut traced = BTreeSet::new();
    let mut traced_files = BTreeSet::new();
    let tables =
        files.iter().filter(|f| f.starts_with("conformance/traced/") && has_extension(f, "toml"));
    for table in tables {
        let doc = std::fs::read_to_string(root()?.join(table))?.parse::<DocumentMut>()?;
        let file =
            doc.get("file").and_then(Item::as_str).ok_or_else(|| format!("{table}: no file"))?;
        if whole.contains_key(file) {
            found.push(format!("{table}: {file} is not ported whole"));
        }
        if !traced_files.insert(file.to_string()) {
            found.push(format!("{table}: another table traces {file}"));
        }
        for row in
            doc.get("case").and_then(Item::as_array_of_tables).iter().flat_map(|rows| rows.iter())
        {
            let case = (file.to_string(), text(row, "name", table)?);
            let shown = format!("{table}: {:?}", case.1);
            match cases.get(&case) {
                None => found.push(format!("{shown}: no case of {file} at the pinned commit")),
                Some(true) => found.push(format!("{shown}: it passes on the wasm runtime")),
                Some(false) => {}
            }
            if !traced.insert(case) {
                found.push(format!("{shown}: traced twice"));
            }
            let tests = row.get("tests").and_then(Item::as_array);
            let phrase = row.get("not_ported").and_then(Item::as_str);
            match (tests.is_some_and(|tests| !tests.is_empty()), phrase.is_some()) {
                (false, false) => found.push(format!("{shown}: no tests and no not_ported")),
                (true, false) => counts.tests += 1,
                (false, true) => counts.not_ported += 1,
                (true, true) => counts.both += 1,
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
    for ((file, name), _) in
        cases.iter().filter(|(case, on_wasm)| !**on_wasm && !traced.contains(*case))
    {
        found.push(format!("{file}: {name:?} passes on no wasm run and is traced in no table"));
    }
    Ok(())
}

/// `docs/what-is-not-ported.md`, its whitespace made single spaces.
fn phrases() -> Fallible<String> {
    let text = std::fs::read_to_string(root()?.join("docs/what-is-not-ported.md"))?;
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn scope() -> Fallible<Scope> {
    let path = "conformance/upstream.toml";
    let doc = std::fs::read_to_string(root()?.join(path))?.parse::<DocumentMut>()?;
    let commit = doc.get("commit").and_then(Item::as_str).ok_or(format!("{path}: no commit"))?;
    let strings = |item: Option<&Item>| -> Fallible<Vec<String>> {
        let array =
            item.and_then(Item::as_array).ok_or(format!("{path}: a list that is not one"))?;
        array
            .iter()
            .map(|glob| {
                Ok(glob.as_str().ok_or(format!("{path}: a glob that is not a string"))?.to_string())
            })
            .collect()
    };
    let globs = strings(doc.get("scope"))?;
    let mut not_ported = Vec::new();
    for group in
        doc.get("not_ported").and_then(Item::as_array_of_tables).iter().flat_map(|g| g.iter())
    {
        let why = text(group, "why", path)?;
        for glob in strings(group.get("files"))? {
            not_ported.push((glob, why.clone()));
        }
    }
    Ok(Scope { commit: commit.to_string(), globs, not_ported })
}

/// The cases of this run's conformance results, from `count-wasm.mjs --cases`.
fn run() -> Fallible<Run> {
    let mut cases_of = command("node")?;
    cases_of.args(["conformance/scripts/count-wasm.mjs", "conformance/results", "--cases"]);
    let doc = read(cases_of)?.parse::<DocumentMut>()?;
    let repo = doc.get("repo").and_then(Item::as_str).ok_or("count-wasm.mjs: no repo")?;
    let mut cases: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for row in
        doc.get("case").and_then(Item::as_array_of_tables).iter().flat_map(|rows| rows.iter())
    {
        let on_wasm =
            row.get("on_wasm").and_then(Item::as_bool).ok_or("count-wasm.mjs: no on_wasm")?;
        let file = text(row, "file", "count-wasm.mjs")?;
        cases.entry(file).or_default().push((text(row, "name", "count-wasm.mjs")?, on_wasm));
    }
    Ok(Run { repo: repo.to_string(), cases })
}

/// The checkout the run read is at the pinned commit, and its files are as the commit has them.
fn pinned(repo: &str, commit: &str, found: &mut Found) -> Fallible<()> {
    let head = read(upstream_git(repo, ["rev-parse", "HEAD"])?)?;
    if head.trim() != commit {
        found.push(format!("{repo} is at {}, not at the pinned {commit}", head.trim()));
    }
    let changed = read(upstream_git(
        repo,
        ["status", "--porcelain", "--untracked-files=no", "--", "packages", "examples"],
    )?)?;
    if !changed.trim().is_empty() {
        found.push(format!("{repo} has changes to its tests the pinned commit does not hold"));
    }
    Ok(())
}

/// The files at the pinned commit that a glob of the scope matches.
fn in_scope(repo: &str, scope: &Scope) -> Fallible<Vec<String>> {
    let listed = read(upstream_git(repo, ["ls-tree", "-r", "--name-only", &scope.commit])?)?;
    Ok(listed
        .lines()
        .filter(|file| scope.globs.iter().any(|glob| matches(glob, file)))
        .map(String::from)
        .collect())
}

fn show(repo: &str, commit: &str, file: &str) -> Fallible<String> {
    read(upstream_git(repo, ["show", &format!("{commit}:{file}")])?)
}

fn show_if_present(repo: &str, commit: &str, file: &str) -> Fallible<Option<String>> {
    let object = format!("{commit}:{file}");
    let present = upstream_git(repo, ["cat-file", "-e", &object])?.status()?.success();
    Ok(if present { Some(show(repo, commit, file)?) } else { None })
}

fn upstream_git<'a>(
    repo: &str,
    args: impl IntoIterator<Item = &'a str>,
) -> Fallible<std::process::Command> {
    let mut git = git(["-C", repo])?;
    git.args(args);
    Ok(git)
}

/// Whether `path` matches `glob`: `**` stands for any directories, `*` for any part of a name.
pub(crate) fn matches(glob: &str, path: &str) -> bool {
    let globs: Vec<&str> = glob.split('/').collect();
    let names: Vec<&str> = path.split('/').collect();
    segments(&globs, &names)
}

fn segments(globs: &[&str], names: &[&str]) -> bool {
    match (globs.split_first(), names.split_first()) {
        (None, None) => true,
        (Some((&"**", rest)), _) => {
            segments(rest, names)
                || names.split_first().is_some_and(|(_, names)| segments(globs, names))
        }
        (Some((glob, rest)), Some((name, names))) => {
            name_matches(glob, name) && segments(rest, names)
        }
        _ => false,
    }
}

fn name_matches(glob: &str, name: &str) -> bool {
    match glob.split_once('*') {
        None => glob == name,
        Some((before, after)) => name.strip_prefix(before).is_some_and(|name| {
            (0..=name.len())
                .filter(|&at| name.is_char_boundary(at))
                .any(|at| name_matches(after, &name[at..]))
        }),
    }
}

fn text(row: &Table, key: &str, source: &str) -> Fallible<String> {
    let value = row.get(key).and_then(Item::as_str);
    Ok(value.ok_or_else(|| format!("{source}: a row with no {key}"))?.to_string())
}
