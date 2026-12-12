//! The tables of `conformance/traced/`: each traces the cases of one upstream file, a row per case,
//! to the Rust tests that pin it, to a phrase of a list of what is not ported, or both. A table of a
//! file the reader cannot read lists its cases by hand: the helper that makes each case and the
//! describes they are in, checked against the file's text.

use crate::cases;
use crate::not_ported::Lists;
use crate::rules::{Found, has_extension};
use crate::traced::Listed;
use crate::upstream::Counts;
use crate::{Fallible, root};
use std::collections::{BTreeMap, BTreeSet};
use toml_edit::{DocumentMut, Item, Table as Toml};

/// A table, read.
pub(crate) struct Table {
    path: String,
    pub(crate) file: String,
    by_hand: Option<ByHand>,
    rows: Vec<Row>,
}

/// How a table lists its cases by hand: each a call of `helper` whose title is a plain string of
/// the file, in the describes `describe` names, outermost first, each a plain string of the file.
struct ByHand {
    helper: String,
    describe: Vec<String>,
}

struct Row {
    name: String,
    tests: Vec<String>,
    not_ported: Option<String>,
}

impl Table {
    /// Every table of `files`.
    pub(crate) fn read_all(files: &[String]) -> Fallible<Vec<Table>> {
        let paths = (files.iter())
            .filter(|f| f.starts_with("conformance/traced/") && has_extension(f, "toml"));
        paths.map(|path| Table::read(path)).collect()
    }

    fn read(path: &str) -> Fallible<Table> {
        let doc = std::fs::read_to_string(root()?.join(path))?.parse::<DocumentMut>()?;
        let file =
            doc.get("file").and_then(Item::as_str).ok_or_else(|| format!("{path}: no file"))?;
        let by_hand = match doc.get("helper") {
            None => None,
            Some(helper) => Some(ByHand {
                helper: helper
                    .as_str()
                    .ok_or_else(|| format!("{path}: a helper that is not a string"))?
                    .to_string(),
                describe: strings(doc.get("describe"), path)?,
            }),
        };
        let mut rows = Vec::new();
        for row in
            doc.get("case").and_then(Item::as_array_of_tables).iter().flat_map(|rows| rows.iter())
        {
            let not_ported = row.get("not_ported").map(|phrase| {
                phrase
                    .as_str()
                    .map(String::from)
                    .ok_or_else(|| format!("{path}: a not_ported that is not a string"))
            });
            rows.push(Row {
                name: text(row, "name", path)?,
                tests: strings(row.get("tests"), path)?,
                not_ported: not_ported.transpose()?,
            });
        }
        Ok(Table { path: path.to_string(), file: file.to_string(), by_hand, rows })
    }

    /// The cases the table lists by hand, if it does, after checking them against `text`, the
    /// file's: each describe and each title is a plain string of it, and it calls the helper once
    /// per row.
    pub(crate) fn listed_by_hand(&self, text: &str, found: &mut Found) -> Option<Vec<String>> {
        let Table { path, file, by_hand, rows } = self;
        let by_hand = by_hand.as_ref()?;
        let strings = cases::strings(text);
        for title in by_hand.describe.iter().filter(|title| !strings.contains(*title)) {
            found.push(format!("{path}: the describe {title:?} is no plain string of {file}"));
        }
        let prefix =
            by_hand.describe.iter().flat_map(|title| [title.as_str(), " "]).collect::<String>();
        for row in rows {
            match row.name.strip_prefix(&prefix) {
                None => {
                    found.push(format!("{path}: {:?} is not in the describe {prefix:?}", row.name));
                }
                Some(title) if !strings.contains(title) => {
                    found.push(format!("{path}: {title:?} is no plain string of {file}"));
                }
                Some(_) => {}
            }
        }
        let helper = &by_hand.helper;
        match cases::calls(text, helper) {
            Ok(calls) if calls != rows.len() => {
                let rows = rows.len();
                found.push(format!("{path}: {rows} rows, and {file} calls {helper} {calls} times"));
            }
            Ok(_) => {}
            Err(misplaced) => {
                found.extend(
                    misplaced.into_iter().map(|problem| format!("{path}: {file}: {problem}")),
                );
            }
        }
        Some(rows.iter().map(|row| row.name.clone()).collect())
    }
}

/// Each row of the tables, against the cases: a row traces a case of its file that passes on no
/// wasm run, once, to tests `cargo test` ran, to a phrase of one list, or both; and every case
/// that passes on no wasm run is traced.
pub(crate) fn rows(
    tables: &[Table],
    listed: &Listed,
    cases: &BTreeMap<(String, String), bool>,
    whole: &BTreeMap<&str, bool>,
    lists: &Lists,
    found: &mut Found,
    counts: &mut Counts,
) -> Fallible<()> {
    let mut traced = BTreeSet::new();
    let mut traced_files = BTreeSet::new();
    for Table { path, file, rows, .. } in tables {
        if whole.contains_key(file.as_str()) {
            found.push(format!("{path}: {file} is not ported whole"));
        }
        if !traced_files.insert(file) {
            found.push(format!("{path}: another table traces {file}"));
        }
        for Row { name, tests, not_ported } in rows {
            let case = (file.clone(), name.clone());
            let shown = format!("{path}: {name:?}");
            match cases.get(&case) {
                None => found.push(format!("{shown}: no case of {file} at the pinned commit")),
                Some(true) => found.push(format!("{shown}: it passes on the wasm runtime")),
                Some(false) => {}
            }
            if !traced.insert(case) {
                found.push(format!("{shown}: traced twice"));
            }
            match (tests.is_empty(), not_ported.as_deref().map(|phrase| lists.of(phrase))) {
                (true, None) => found.push(format!("{shown}: no tests and no not_ported")),
                (false, None) => counts.tests += 1,
                (_, Some(Err(problem))) => found.push(format!("{shown}: {problem}")),
                (true, Some(Ok(list))) => counts.not_ported.add(list),
                (false, Some(Ok(list))) => counts.both.add(list),
            }
            for test in tests {
                if let Some(problem) = listed.problem(test)? {
                    found.push(format!("{shown}: {problem}"));
                }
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

/// The strings of a list, none when it is absent.
pub(crate) fn strings(item: Option<&Item>, source: &str) -> Fallible<Vec<String>> {
    let Some(item) = item else { return Ok(Vec::new()) };
    let array = item.as_array().ok_or_else(|| format!("{source}: a list that is not one"))?;
    (array.iter())
        .map(|value| {
            Ok(value
                .as_str()
                .ok_or_else(|| format!("{source}: a list of what is not strings"))?
                .to_string())
        })
        .collect()
}

pub(crate) fn text(row: &Toml, key: &str, source: &str) -> Fallible<String> {
    let value = row.get(key).and_then(Item::as_str);
    Ok(value.ok_or_else(|| format!("{source}: a row with no {key}"))?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
const scenario = (name: string, run: Run) => it.effect(name, () => run());
describe("Domain backfill (simulated)", () => {
  scenario("one source, one key", (sim) => backfill(sim, 1));
  scenario("a hot key", (sim) => backfill(sim, 25));
});
"#;

    fn row(name: &str) -> Row {
        Row { name: name.to_string(), tests: Vec::new(), not_ported: None }
    }

    #[test]
    fn a_table_listed_by_hand_is_held_to_the_text_of_its_file() {
        let table = Table {
            path: "Backfill.toml".to_string(),
            file: "Backfill.test.ts".to_string(),
            by_hand: Some(ByHand {
                helper: "scenario".to_string(),
                describe: vec!["Domain backfill (simulated)".to_string(), "inner".to_string()],
            }),
            rows: vec![
                row("Domain backfill (simulated) inner one source, one key"),
                row("Domain backfill (simulated) inner two keys"),
                row("Domain backfill (simulated) a hot key"),
            ],
        };
        let mut found = Found::new();
        let listed = table.listed_by_hand(FILE, &mut found).map(|names| names.len());
        assert_eq!(listed, Some(3));
        assert_eq!(
            found,
            [
                "Backfill.toml: the describe \"inner\" is no plain string of Backfill.test.ts",
                "Backfill.toml: \"two keys\" is no plain string of Backfill.test.ts",
                "Backfill.toml: \"Domain backfill (simulated) a hot key\" is not in the describe \
                 \"Domain backfill (simulated) inner \"",
                "Backfill.toml: 3 rows, and Backfill.test.ts calls scenario 2 times",
            ]
        );
    }
}
