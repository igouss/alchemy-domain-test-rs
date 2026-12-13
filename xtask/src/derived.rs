//! The check that a derive's expansion names only what a user learns: each path it writes into
//! `alchemy-domain-test` is written whole, and names an item of that crate's public API, not a
//! module, and not one of the support items only a derive ever wrote.

use crate::reach;
use crate::rules::{Found, has_extension};
use crate::{Fallible, root};
use std::collections::HashMap;

/// The crate the derives expand into, as their paths name it.
const CRATE: &str = "alchemy_domain_test";

/// The support items a derive once wrote and no user did: each is designed away into what a
/// user learns, so a derive that names one again brings it back.
const REFUSED: [&str; 10] = [
    "view::ViewSources",
    "policy::PolicySources",
    "projection::ProjectionSources",
    "message::VariantTags",
    "story::IntLiteral",
    "story::FloatLiteral",
    "story::StrLiteral",
    "story::ArrayLiteral",
    "read::UnguardedView",
    "read::UnguardedStream",
];

/// A path into the crate a derive writes, as its source spells it.
#[derive(Debug, PartialEq)]
enum Written {
    /// Its segments after the crate's name, each written out.
    Whole(Vec<String>),
    /// Cut by an interpolation (`::#name`) after the segments before it.
    Cut(Vec<String>),
}

/// The paths into the crate each Rust file under `derive/src/` writes, and each problem of
/// one, `file:line: ..`, as [`problem`] says it. The listing read is the checked-in snapshot,
/// which the `public-api` check holds to the crate's API as it is.
pub(crate) fn check(files: &[String]) -> Fallible<(Found, usize)> {
    let listing =
        std::fs::read_to_string(root()?.join("xtask/public-api/alchemy-domain-test.txt"))?;
    let items = listed(&listing);
    let (mut found, mut checked) = (Found::new(), 0);
    for file in files.iter().filter(|f| f.starts_with("derive/src/") && has_extension(f, "rs")) {
        let text = std::fs::read_to_string(root()?.join(file))?;
        for (line, path) in written(&text) {
            checked += 1;
            if let Some(problem) = problem(&items, &path) {
                found.push(format!("{file}:{line}: {problem}"));
            }
        }
    }
    Ok((found, checked))
}

/// Each item a listing declares, by its path, with its kind.
fn listed(listing: &str) -> HashMap<String, &str> {
    listing.lines().filter_map(reach::item).map(|(kind, path)| (path, kind)).collect()
}

/// What is wrong with a path a derive writes, if anything.
fn problem(items: &HashMap<String, &str>, path: &Written) -> Option<String> {
    let segments = match path {
        Written::Cut(before) => {
            let before = [CRATE].into_iter().chain(before.iter().map(String::as_str));
            let before = before.collect::<Vec<_>>().join("::");
            return Some(format!("::{before}::# is cut by an interpolation: write it whole"));
        }
        Written::Whole(segments) => segments.join("::"),
    };
    let full = format!("{CRATE}::{segments}");
    match items.get(&full) {
        _ if segments.is_empty() => Some(format!("::{CRATE} names no item in it")),
        None => Some(format!("::{full} is not an item of the public API")),
        Some(&"mod") => Some(format!("::{full} is a module: name the item in it")),
        Some(_) if REFUSED.iter().any(|item| inside(&segments, item)) => {
            Some(format!("::{full} is a support item no user writes"))
        }
        Some(_) => None,
    }
}

/// Whether `path` is `item`, or an associated item of it.
fn inside(path: &str, item: &str) -> bool {
    path.strip_prefix(item).is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
}

/// Each path into the crate `text` writes (`::`, the crate's name, then `::` and a name, as
/// many times as it does, with any whitespace between), with its line.
fn written(text: &str) -> Vec<(usize, Written)> {
    let mut paths = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let mut rest = line;
        while let Some(at) = rest.find(CRATE) {
            let before = rest[..at].trim_end();
            rest = &rest[at + CRATE.len()..];
            let named = rest.starts_with(|c: char| !c.is_alphanumeric() && c != '_');
            if before.ends_with("::") && (named || rest.is_empty()) {
                let (path, after) = segments(rest);
                paths.push((number + 1, path));
                rest = after;
            }
        }
    }
    paths
}

/// The segments `rest`, the text after the crate's name, goes on with, and the text after them.
fn segments(mut rest: &str) -> (Written, &str) {
    let mut segments = Vec::new();
    while let Some(after) = rest.trim_start().strip_prefix("::") {
        let after = after.trim_start();
        if after.starts_with('#') {
            return (Written::Cut(segments), after);
        }
        let end = after.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(after.len());
        if end == 0 {
            break;
        }
        segments.push(after[..end].to_string());
        rest = &after[end..];
    }
    (Written::Whole(segments), rest)
}

#[cfg(test)]
mod tests {
    use super::{Written, inside, listed, problem, written};

    const LISTING: &str = "\
pub mod alchemy_domain_test::view
pub trait alchemy_domain_test::view::View: alchemy_domain_test::block::Block
pub struct alchemy_domain_test::view::ViewSources<V>
pub fn alchemy_domain_test::view::ViewSources<V>::from<S>(&mut self) -> &mut Self
pub trait alchemy_domain_test::story::Literal<L>
pub fn alchemy_domain_test::story::Literal::from_literal(L) -> Self
";

    fn whole(segments: &[&str]) -> Written {
        Written::Whole(segments.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_path_is_read_whole_with_its_spaces_and_its_line() {
        let text = "quote!(::alchemy_domain_test::view::View)\nquote!(:: alchemy_domain_test :: story :: Literal::from_literal(#lit)); // alchemy_domain_test::x";
        assert_eq!(
            written(text),
            [(1, whole(&["view", "View"])), (2, whole(&["story", "Literal", "from_literal"]))]
        );
    }

    #[test]
    fn a_path_an_interpolation_cuts_is_read_cut() {
        assert_eq!(
            written("quote!(::alchemy_domain_test::story::#kind::from_literal)"),
            [(1, Written::Cut(vec!["story".to_string()]))]
        );
        assert_eq!(written("quote!(::alchemy_domain_test)"), [(1, whole(&[]))]);
    }

    #[test]
    fn a_listed_item_passes_and_a_module_a_support_item_an_unlisted_or_cut_path_does_not() {
        let items = listed(LISTING);
        assert_eq!(problem(&items, &whole(&["view", "View"])), None);
        assert_eq!(problem(&items, &whole(&["story", "Literal", "from_literal"])), None);
        let problems = [
            whole(&["view"]),
            whole(&["view", "ViewSources"]),
            whole(&["view", "ViewSources", "from"]),
            whole(&["view", "Sources"]),
            whole(&[]),
            Written::Cut(vec!["story".to_string()]),
        ]
        .map(|path| problem(&items, &path));
        assert_eq!(
            problems,
            [
                Some("::alchemy_domain_test::view is a module: name the item in it".to_string()),
                Some(
                    "::alchemy_domain_test::view::ViewSources is a support item no user writes"
                        .to_string()
                ),
                Some(
                    "::alchemy_domain_test::view::ViewSources::from is a support item no user \
                     writes"
                        .to_string()
                ),
                Some(
                    "::alchemy_domain_test::view::Sources is not an item of the public API"
                        .to_string()
                ),
                Some("::alchemy_domain_test names no item in it".to_string()),
                Some(
                    "::alchemy_domain_test::story::# is cut by an interpolation: write it whole"
                        .to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_support_item_holds_its_associated_items_and_no_item_named_longer() {
        assert!(inside("story::ArrayLiteral", "story::ArrayLiteral"));
        assert!(inside("story::ArrayLiteral::from_literal", "story::ArrayLiteral"));
        assert!(!inside("story::StrLiterals", "story::StrLiteral"));
    }
}
