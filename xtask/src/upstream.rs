//! The `traced` check: every test case of the upstream files in scope, at the commit
//! `conformance/upstream.toml` pins, is in one state. It passes on the wasm runtime in this run's
//! conformance results; or a row of `conformance/traced/` traces it to the Rust tests that pin
//! it, to a phrase of a list of what is not ported, or both; or its whole file is not ported.

use crate::cases::{self, Read};
use crate::not_ported::{Lists, PerList};
use crate::process::{command, read};
use crate::rules::Found;
use crate::tables::{self, Table, strings, text};
use crate::traced::Listed;
use crate::tree::git;
use crate::{Fallible, root};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;
use toml_edit::{DocumentMut, Item};

/// How many cases there are, and in each state: a case traced to what is not ported counts in
/// the list its phrase is in, a planned one in its step.
#[derive(Default)]
pub(crate) struct Counts {
    cases: usize,
    on_wasm: usize,
    /// Rows that name only tests.
    pub(crate) tests: usize,
    /// Rows that name only a phrase of what is not ported.
    pub(crate) not_ported: PerList,
    /// Rows that name tests and a phrase.
    pub(crate) both: PerList,
    /// Files not ported whole, by their group's phrase.
    whole_files: PerList,
    /// Of them, the files the reader cannot read.
    unread: usize,
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Counts { cases, on_wasm, tests, not_ported, both, whole_files, unread } = self;
        write!(
            f,
            "cases={cases} (on wasm {on_wasm}; tests {tests}; not ported: {not_ported}; both: \
             {both}), files not ported whole: {whole_files} (unread {unread})"
        )
    }
}

/// What `conformance/upstream.toml` says.
struct Scope {
    commit: String,
    globs: Vec<String>,
    /// Each glob of files not ported whole, with the phrase that says why, and whether its
    /// files are ones the reader cannot read.
    not_ported: Vec<(String, String, bool)>,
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
    let lists = Lists::read()?;
    let tables = Table::read_all(files)?;
    let mut counts = Counts::default();
    let mut whole: BTreeMap<&str, bool> = BTreeMap::new();
    for (glob, phrase, unread) in &scope.not_ported {
        let matched: Vec<&String> = in_scope.iter().filter(|file| matches(glob, file)).collect();
        if matched.is_empty() {
            found.push(format!("upstream.toml: not_ported {glob} matches no file in scope"));
        }
        let list = lists.of(phrase);
        if let Err(problem) = &list {
            found.push(format!("upstream.toml: {problem}"));
        }
        for file in matched {
            if whole.insert(file, *unread).is_some() {
                found.push(format!("upstream.toml: {file} is not ported whole by two globs"));
            } else if let Ok(list) = &list {
                counts.whole_files.add(list.clone());
                counts.unread += usize::from(*unread);
            }
        }
    }
    for file in run.cases.keys().filter(|file| !in_scope.contains(*file)) {
        found.push(format!("{file}: run by conformance, and not in scope"));
    }
    let mut cases: BTreeMap<(String, String), bool> = BTreeMap::new();
    for file in &in_scope {
        let text = show(&run.repo, &scope.commit, file)?;
        let read_here = cases::read(&text);
        let problems = problems_of(&run.repo, &scope.commit, file, &read_here)?;
        if let Some(unread) = whole.get(file.as_str()) {
            whole_file(file, &run, &problems, *unread, &mut found);
            continue;
        }
        let by_hand = (tables.iter().find(|table| table.file == *file))
            .and_then(|table| table.listed_by_hand(&text, &mut found));
        let named = if let Some(names) = by_hand {
            if run.cases.contains_key(file) {
                found.push(format!("{file}: listed by hand, and run by conformance"));
            }
            if problems.is_empty() {
                found.push(format!("{file}: listed by hand, and the reader reads it"));
            }
            names.into_iter().map(|name| (name, false)).collect()
        } else if let Some(ran) = run.cases.get(file) {
            let mut ran_names: Vec<&String> = ran.iter().map(|(name, _)| name).collect();
            let mut read_names: Vec<&String> = read_here.cases.iter().collect();
            ran_names.sort();
            read_names.sort();
            if read_here.problems.is_empty() && read_names != ran_names {
                found.push(format!("{file}: the cases read from its text are not the run's"));
            }
            ran.clone()
        } else {
            found.extend(problems.iter().map(|problem| format!("{file}: {problem}")));
            read_here.cases.into_iter().map(|name| (name, false)).collect()
        };
        for (name, on_wasm) in named {
            if cases.insert((file.clone(), name.clone()), on_wasm).is_some() {
                found.push(format!("{file}: two cases are named {name:?}"));
            }
        }
    }
    counts.cases = cases.len();
    counts.on_wasm = cases.values().filter(|on_wasm| **on_wasm).count();
    tables::rows(&tables, &listed, &cases, &whole, &lists, &mut found, &mut counts)?;
    Ok((found, counts))
}

/// A file not ported whole: no case of it passes on wasm, and the reader reads it (`problems`,
/// what keeps it from reading it, is empty), unless its group lists it `unread`, and then the
/// reader cannot.
fn whole_file(file: &str, run: &Run, problems: &[String], unread: bool, found: &mut Found) {
    let ported = run.cases.get(file).is_some_and(|cases| cases.iter().any(|(_, on)| *on));
    if ported {
        found.push(format!("{file}: not ported whole, and a case of it passes on wasm"));
    }
    match (unread, problems.first()) {
        (true, None) => found.push(format!("{file}: listed unread, and the reader reads it")),
        (false, Some(problem)) => found.push(format!(
            "{file}: not ported whole, and the reader cannot read it ({problem}): list its cases by \
             hand in a table of conformance/traced/"
        )),
        _ => {}
    }
}

/// What keeps the cases of `file`, read from its text, from being all its cases.
fn problems_of(repo: &str, commit: &str, file: &str, read_here: &Read) -> Fallible<Vec<String>> {
    let mut problems = read_here.problems.clone();
    if read_here.cases.is_empty() {
        problems.push("no test call read".to_string());
    }
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    for import in &read_here.imports {
        let path = crate::docs::joined(dir, import);
        let candidates = [path.clone(), format!("{path}.ts"), format!("{path}/index.ts")];
        for candidate in candidates {
            let Some(text) = show_if_present(repo, commit, &candidate)? else { continue };
            let imported = cases::read(&text);
            if !imported.cases.is_empty() || !imported.problems.is_empty() {
                problems.push(format!("imports {candidate}, which declares tests"));
            }
            break;
        }
    }
    Ok(problems)
}

fn scope() -> Fallible<Scope> {
    let path = "conformance/upstream.toml";
    let doc = std::fs::read_to_string(root()?.join(path))?.parse::<DocumentMut>()?;
    let commit = doc.get("commit").and_then(Item::as_str).ok_or(format!("{path}: no commit"))?;
    let globs = strings(Some(doc.get("scope").ok_or(format!("{path}: no scope"))?), path)?;
    let mut not_ported = Vec::new();
    for group in
        doc.get("not_ported").and_then(Item::as_array_of_tables).iter().flat_map(|g| g.iter())
    {
        let why = text(group, "why", path)?;
        for (key, unread) in [("files", false), ("unread", true)] {
            for glob in strings(group.get(key), path)? {
                not_ported.push((glob, why.clone(), unread));
            }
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
