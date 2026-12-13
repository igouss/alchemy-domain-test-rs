//! The checks that read the repository's files: every crate on the workspace's lints, nothing
//! that relaxes a lint, no file near the commit hook's limit, and the tripwire scan.

use crate::Fallible;
use crate::process::read;
use crate::tree::git;
use std::path::Path;
use toml_edit::{DocumentMut, Item};

/// The largest file the gate lets through. The owner's commit hook refuses 20000 bytes; the
/// margin is for the change that would cross it.
const MAX_BYTES: u64 = 18_000;

/// What a check found: nothing, or each problem.
pub(crate) type Found = Vec<String>;

/// Every file a commit of the whole tree would hold: the tracked ones and the new ones the
/// ignore rules do not hide.
pub(crate) fn files() -> Fallible<Vec<String>> {
    let listed = read(git(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?)?;
    let mut files: Vec<String> =
        listed.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
    files.sort();
    files.dedup();
    files.retain(|f| Path::new(f).is_file());
    Ok(files)
}

/// Whether `file`'s extension is `extension`.
pub(crate) fn has_extension(file: &str, extension: &str) -> bool {
    Path::new(file).extension().is_some_and(|ext| ext == extension)
}

pub(crate) fn manifest(path: &str) -> Fallible<DocumentMut> {
    let text = std::fs::read_to_string(crate::root()?.join(path))?;
    Ok(text.parse::<DocumentMut>().map_err(|error| format!("{path}: {error}"))?)
}

/// The text at `keys`, a table's path then its key, of the TOML file `path`.
pub(crate) fn text_at(path: &str, keys: &[&str]) -> Fallible<String> {
    let doc = manifest(path)?;
    let item = keys.iter().fold(doc.as_item(), |item, key| item.get(key).unwrap_or(&Item::None));
    let text = item.as_str().ok_or_else(|| format!("{path} has no text at {}", keys.join(".")))?;
    Ok(text.to_string())
}

/// Each member's manifest, and the root's: its `[lints]` is exactly `workspace = true`. And no
/// lint in `[workspace.lints]` is at `allow`.
pub(crate) fn lint_tables() -> Fallible<Found> {
    let root = manifest("Cargo.toml")?;
    let mut found = Found::new();
    let members = root.get("workspace").and_then(|w| w.get("members")).and_then(Item::as_array);
    let Some(members) = members else {
        return Ok(vec!["Cargo.toml has no [workspace] members".into()]);
    };
    let mut manifests = vec!["Cargo.toml".to_string()];
    for member in members {
        match member.as_str() {
            Some(member) if !member.contains('*') => manifests.push(format!("{member}/Cargo.toml")),
            _ => found.push(format!("a member that is not a plain path: {:?}", member.as_str())),
        }
    }
    for path in &manifests {
        let lints = manifest(path)?.get("lints").and_then(Item::as_table_like).map(|lints| {
            lints.iter().map(|(key, value)| (key.to_string(), value.as_bool())).collect::<Vec<_>>()
        });
        if lints != Some(vec![("workspace".to_string(), Some(true))]) {
            found.push(format!("{path}: [lints] is not exactly `workspace = true`"));
        }
    }
    let tools = root.get("workspace").and_then(|w| w.get("lints")).and_then(Item::as_table_like);
    for (tool, lints) in tools.iter().flat_map(|tools| tools.iter()) {
        for (lint, level) in lints.as_table_like().iter().flat_map(|lints| lints.iter()) {
            let level = level.as_str().or_else(|| level.get("level").and_then(Item::as_str));
            if !matches!(level, Some("warn" | "deny" | "forbid")) {
                found.push(format!("[workspace.lints.{tool}] {lint} is at {level:?}"));
            }
        }
    }
    Ok(found)
}

/// The clippy lints `[workspace.lints.clippy]` puts at `deny`, as `clippy::<lint>`: the gate
/// forbids them in every crate but the wasm binding (see `gates::clippy_forbidding`).
pub(crate) fn denied_clippy_lints() -> Fallible<Vec<String>> {
    let root = manifest("Cargo.toml")?;
    let lints = root.get("workspace").and_then(|w| w.get("lints")).and_then(|l| l.get("clippy"));
    let lints =
        lints.and_then(Item::as_table_like).ok_or("Cargo.toml has no [workspace.lints.clippy]")?;
    let denied = lints.iter().filter(|(_, level)| {
        level.as_str().or_else(|| level.get("level").and_then(Item::as_str)) == Some("deny")
    });
    Ok(denied.map(|(lint, _)| format!("clippy::{lint}")).collect())
}

/// The settings clippy.toml may hold, each at the one value it may have: one that makes
/// exported items linted as any other, and the scoping of `unwrap` and `expect` to test code.
const CLIPPY_SETTINGS: [(&str, bool); 3] = [
    ("avoid-breaking-exported-api", false),
    ("allow-unwrap-in-tests", true),
    ("allow-expect-in-tests", true),
];

/// clippy.toml holds only `CLIPPY_SETTINGS`, and no other clippy or cargo configuration in the
/// tree could change a lint: no second clippy.toml, and a cargo configuration that only aliases
/// this command.
pub(crate) fn lint_config(files: &[String]) -> Fallible<Found> {
    let mut found = Found::new();
    let clippy = manifest("clippy.toml")?;
    for (key, value) in clippy.iter() {
        let allowed = CLIPPY_SETTINGS.iter().find(|(name, _)| *name == key);
        if allowed.is_none_or(|(_, wanted)| value.as_bool() != Some(*wanted)) {
            found.push(format!(
                "clippy.toml: {key} is not a setting it may hold, at the value it may have"
            ));
        }
    }
    for file in files {
        let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let clippy_elsewhere =
            matches!(name, "clippy.toml" | ".clippy.toml") && file != "clippy.toml";
        let cargo_elsewhere = file.contains(".cargo/config") && file != ".cargo/config.toml";
        if clippy_elsewhere || cargo_elsewhere {
            found.push(format!("{file}: a configuration the gate does not read"));
        }
    }
    let cargo = manifest(".cargo/config.toml")?;
    let keys: Vec<String> = cargo.iter().map(|(key, _)| key.to_string()).collect();
    let aliases = cargo.get("alias").and_then(Item::as_table_like);
    let only_xtask = aliases.is_some_and(|a| a.len() == 1 && a.get("xtask").is_some());
    if keys != ["alias"] || !only_xtask {
        found.push(".cargo/config.toml holds more than the xtask alias".into());
    }
    Ok(found)
}

/// No file is over `MAX_BYTES` but those git marks `linguist-generated`, as the commit hook
/// exempts them.
pub(crate) fn sizes(files: &[String]) -> Fallible<Found> {
    let mut check = git(["check-attr", "-z", "linguist-generated", "--"])?;
    check.args(files);
    let attrs = read(check)?;
    let fields: Vec<&str> = attrs.split('\0').collect();
    let (triples, _) = fields.as_chunks::<3>();
    let generated: Vec<&str> = (triples.iter())
        .filter(|[_, _, value]| matches!(*value, "set" | "true"))
        .map(|[path, _, _]| *path)
        .collect();
    let mut found = Found::new();
    for file in files {
        let bytes = std::fs::metadata(crate::root()?.join(file))?.len();
        if bytes > MAX_BYTES && !generated.contains(&file.as_str()) {
            found.push(format!("{file} is {bytes} bytes"));
        }
    }
    Ok(found)
}

/// Where users' home directories are, each with the separator that ends a user's name.
const HOMES: [(&str, char); 3] = [("/home/", '/'), ("/Users/", '/'), (":\\Users\\", '\\')];

/// No file names a user's home directory (`/home/<user>/`, `/Users/<user>/`, `C:\Users\<user>\`):
/// such a path is one machine's. A generated file is no exception: it is regenerated without one.
pub(crate) fn home_paths(files: &[String]) -> Fallible<Found> {
    let mut found = Found::new();
    for file in files {
        let bytes = std::fs::read(crate::root()?.join(file))?;
        for (n, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if names_a_home(line) {
                found.push(format!("{file}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    Ok(found)
}

/// Whether `line` holds a root of `HOMES`, then a user's name, then the root's separator.
fn names_a_home(line: &str) -> bool {
    HOMES.iter().any(|(root, separator)| {
        line.match_indices(root).any(|(at, _)| {
            let after = &line[at + root.len()..];
            let user = after.find(|c: char| !(c.is_alphanumeric() || "._-".contains(c)));
            user.is_some_and(|end| end > 0 && after[end..].starts_with(*separator))
        })
    })
}

/// The text a lint relaxation or a parked note is written with: in Rust, an attribute that
/// allows or expects a lint, a `cfg_attr` that does, a hidden item, a to-do marker; in a
/// manifest, the word that allows a lint; and each `cfg` outside a seam ([`seams`]). Rewording
/// passes it, so it is a tripwire, not a proof.
pub(crate) fn tripwire(files: &[String]) -> Fallible<(Found, usize, usize)> {
    let levels = ["allow", "expect"];
    let mut rust: Vec<String> =
        levels.iter().flat_map(|l| [format!("#[{l}"), format!("#![{l}")]).collect();
    rust.push(format!("{}(", levels[0]));
    rust.push(format!("{}(clippy", levels[1]));
    rust.push(format!("doc({})", "hidden"));
    rust.extend(["todo", "fixme"].map(str::to_uppercase));
    let mut found = Found::new();
    let (mut in_rust, mut in_manifests) = (0, 0);
    for file in files {
        let is_manifest = file.ends_with("Cargo.toml");
        if !(has_extension(file, "rs") || is_manifest) {
            continue;
        }
        let text = std::fs::read_to_string(crate::root()?.join(file))?;
        for (n, line) in text.lines().enumerate() {
            let hit = if is_manifest {
                line.contains(levels[0])
            } else {
                rust.iter().any(|p| line.contains(p.as_str()))
            };
            if hit {
                if is_manifest {
                    in_manifests += 1;
                } else {
                    in_rust += 1;
                }
                found.push(format!("{file}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    let seams = seams(files)?;
    in_rust += seams.len();
    found.extend(seams);
    Ok((found, in_rust, in_manifests))
}

/// Each `cfg` of a feature that gates anything but a module, what re-exports one, or a variant of
/// an enum marked `#[non_exhaustive]`, and each `cfg` of tests that gates anything but a module: a
/// feature, and the tests, are each a seam of whole modules, never an item or a field compiled in
/// some builds only; a feature may add a variant only where every user already has a wildcard
/// arm for one. `cfg(doctest)` and `cfg(panic = ..)` name neither. It reads the item after the
/// attributes and the enclosing block by its braces, so it is a tripwire.
pub(crate) fn seams(files: &[String]) -> Fallible<Found> {
    let mut found = Found::new();
    for file in files.iter().filter(|file| has_extension(file, "rs")) {
        let text = std::fs::read_to_string(crate::root()?.join(file))?;
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let Some(condition) = line.trim().strip_prefix("#[cfg(") else { continue };
            let unquoted: String = condition.split('"').step_by(2).collect();
            let words: Vec<&str> =
                unquoted.split(|c: char| !(c.is_alphanumeric() || c == '_')).collect();
            let (tests, feature) = (words.contains(&"test"), words.contains(&"feature"));
            if !(tests || feature) {
                continue;
            }
            let after = condition.split_once(")]").map_or("", |(_, after)| after.trim());
            let item = std::iter::once(after)
                .chain(lines[n + 1..].iter().map(|line| line.trim()))
                .find(|line| !line.is_empty() && !line.starts_with("#["))
                .unwrap_or_default();
            let item = item.strip_prefix("pub").map_or(item, |rest| {
                rest.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(rest, |(_, r)| r)
            });
            let kind = item.split_whitespace().next().unwrap_or_default();
            let added = feature && !tests && (kind == "use" || in_non_exhaustive_enum(&lines[..n]));
            if !(kind == "mod" || added) {
                let gates = if tests { "tests" } else { "a feature" };
                found.push(format!(
                    "{file}:{}: a cfg of {gates} gates only a module{}: {}",
                    n + 1,
                    if tests {
                        ""
                    } else {
                        ", a re-export of one or a variant of a non_exhaustive enum"
                    },
                    line.trim()
                ));
            }
        }
    }
    Ok(found)
}

/// Whether what follows `above` is directly in the body of an enum marked `#[non_exhaustive]`: the
/// line that opens the block it is in, found by counting braces back, declares an enum, and an
/// attribute over it is `#[non_exhaustive]`.
fn in_non_exhaustive_enum(above: &[&str]) -> bool {
    let mut open = 0_isize;
    let Some(opens) = above.iter().rposition(|line| {
        open += line.matches('{').count().cast_signed() - line.matches('}').count().cast_signed();
        open > 0
    }) else {
        return false;
    };
    let declared = above[opens].trim();
    let declared = declared.strip_prefix("pub").map_or(declared, |rest| {
        rest.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(rest, |(_, r)| r)
    });
    declared.trim_start().starts_with("enum ")
        && (above[..opens].iter().rev().map(|line| line.trim()))
            .take_while(|line| line.starts_with("#[") || line.starts_with("//"))
            .any(|line| line == "#[non_exhaustive]")
}

/// Lines of Rust, JavaScript and Gherkin in each source directory, as the hill-climb measures
/// them, with the lines of the feature modules in `src` shown as parts of it: an observation,
/// not a check.
pub(crate) fn line_counts(files: &[String]) -> Fallible<String> {
    let dirs: [(&str, &[&str]); 6] = [
        ("src", &["src/prove", "src/wasm"]),
        ("tests", &[]),
        ("derive/src", &[]),
        ("examples", &[]),
        ("wasm/src", &[]),
        ("wasm/smoke", &[]),
    ];
    let lines = |dir: &str| -> Fallible<usize> {
        let mut lines = 0;
        for file in files.iter().filter(|f| f.starts_with(&format!("{dir}/"))) {
            if [".rs", ".mjs", ".feature"].iter().any(|ext| file.ends_with(ext))
                && !file.contains("node_modules")
            {
                lines += std::fs::read_to_string(crate::root()?.join(file))?.matches('\n').count();
            }
        }
        Ok(lines)
    };
    let mut shown = Vec::new();
    for (dir, parts) in dirs {
        shown.push(format!("{dir}={}", lines(dir)?));
        if !parts.is_empty() {
            let parts: Fallible<Vec<String>> =
                parts.iter().map(|part| Ok(format!("{part}={}", lines(part)?))).collect();
            shown.push(format!("(of it {})", parts?.join(" ")));
        }
    }
    Ok(shown.join(" "))
}
