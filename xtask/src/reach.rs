//! The check that a public API names only what its user can name: each path a listing's line
//! names, outside its generics and its `where` clause, is an item the listing holds, or is inside
//! a listed item that is not a module. A path through a module that is not public names a type a
//! user is handed, and can neither import nor read the docs of.

use std::collections::{BTreeMap, HashMap};

/// The words between `pub` and a declaration's path: the last one is its kind.
const QUALIFIERS: [&str; 16] = [
    "mod", "use", "struct", "enum", "union", "trait", "type", "fn", "macro", "const", "static",
    "async", "unsafe", "auto", "proc", "extern",
];

/// Each path `listing`, a listing of `krate`, names that no listed item is, nor is inside one
/// that is not a module, with how many of its lines name it.
pub(crate) fn unnameable(listing: &str, krate: &str) -> BTreeMap<String, usize> {
    let root = krate.replace('-', "_");
    let items: HashMap<String, &str> =
        listing.lines().filter_map(item).map(|(kind, path)| (path, kind)).collect();
    let nameable = |path: &str| {
        let segments: Vec<&str> = path.split("::").collect();
        items.contains_key(path)
            || (2..segments.len())
                .any(|k| items.get(&segments[..k].join("::")).is_some_and(|kind| *kind != "mod"))
    };
    let mut found = BTreeMap::new();
    for line in listing.lines() {
        for path in paths(&masked(line, &root), &root) {
            if !nameable(&path) {
                *found.entry(path).or_insert(0) += 1;
            }
        }
    }
    found
}

/// The line without the attributes before its declaration.
fn declaration(line: &str) -> &str {
    let mut rest = line;
    while rest.starts_with("#[") {
        match rest.split_once("] ") {
            Some((_, after)) => rest = after,
            None => break,
        }
    }
    rest
}

/// The kind and the path of the item a line declares (`pub struct a::B`), if it declares one.
pub(crate) fn item(line: &str) -> Option<(&str, String)> {
    let mut rest = declaration(line).strip_prefix("pub ")?;
    let mut kind = None;
    while let Some((word, after)) = rest.split_once(' ')
        && QUALIFIERS.contains(&word)
    {
        kind = Some(word);
        rest = after;
    }
    let mut path = String::new();
    let (mut depth, mut previous) = (0_usize, ' ');
    for c in rest.chars() {
        match c {
            '<' => depth += 1,
            '>' if previous != '-' => depth = depth.saturating_sub(1),
            ' ' | '(' if depth == 0 => break,
            _ if depth == 0 => path.push(c),
            _ => {}
        }
        previous = c;
    }
    Some((kind?, path.trim_end_matches([':', '!']).to_string()))
}

/// Where the `<` at `at` is closed, or the last place when it is not.
fn closing(s: &[char], at: usize) -> usize {
    let mut depth = 0_usize;
    for j in at..s.len() {
        if s[j] == '<' {
            depth += 1;
        } else if s[j] == '>' && j > 0 && s[j - 1] != '-' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return j;
            }
        }
    }
    s.len().saturating_sub(1)
}

/// Where `word` is in `s` from `from` on.
fn find(s: &[char], word: &str, from: usize) -> Option<usize> {
    let word: Vec<char> = word.chars().collect();
    let at = s.get(from..)?.windows(word.len()).position(|window| window == word.as_slice())?;
    Some(from + at)
}

/// The line with what does not name a type its user is handed blanked out: its `where` clause,
/// a projection's trait (`<T as Trait>`), the trait of an `impl Trait` and each bound after a
/// `+`, an `impl`'s generics, a declaration's generics, a trait's supertraits and an associated
/// type's bounds.
fn masked(line: &str, root: &str) -> Vec<char> {
    let text = declaration(line);
    let mut s: Vec<char> = text.chars().collect();
    if let Some(start) = find(&s, " where ", 0) {
        s[start..].fill(' ');
    }
    let projection = format!(" as {root}::");
    let mut from = 0;
    while let Some(start) = find(&s, &projection, from) {
        let end = (start + projection.len()..s.len())
            .find(|&j| !(s[j].is_alphanumeric() || s[j] == '_' || s[j] == ':'))
            .unwrap_or(s.len());
        s[start..end].fill(' ');
        from = end;
    }
    for bound in [format!(" impl {root}::"), format!("(impl {root}::"), format!("+ {root}::")] {
        let mut from = 0;
        while let Some(start) = find(&s, &bound, from) {
            let path = start + bound.len() - root.len() - 2;
            let end = (path..s.len())
                .find(|&j| !(s[j].is_alphanumeric() || s[j] == '_' || s[j] == ':'))
                .unwrap_or(s.len());
            s[path..end].fill(' ');
            from = end;
        }
    }
    if text.starts_with("impl<") {
        let end = closing(&s, 4);
        s[4..=end].fill(' ');
        return s;
    }
    if text.starts_with("pub ") {
        let mut depth = 0_isize;
        let end = (4..s.len())
            .find(|&j| {
                let (previous, next) = (s[j - 1], s.get(j + 1).copied());
                match s[j] {
                    '<' => {
                        depth += 1;
                        false
                    }
                    '>' if previous != '-' => {
                        depth -= 1;
                        false
                    }
                    '(' => depth == 0,
                    ':' => depth == 0 && previous != ':' && next != Some(':'),
                    '=' => depth == 0 && previous == ' ',
                    _ => false,
                }
            })
            .unwrap_or(s.len());
        let mut j = 0;
        while j < end {
            if s[j] == '<' {
                let close = closing(&s, j).min(end);
                s[j..=close].fill(' ');
                j = close;
            }
            j += 1;
        }
        let bounded = item(line).is_some_and(|(kind, _)| matches!(kind, "trait" | "type"));
        if bounded && s.get(end) == Some(&':') {
            s[end..].fill(' ');
        }
    }
    s
}

/// Each path of the crate `root` that `s` names: `root::a::B`, as far as it goes.
fn paths(s: &[char], root: &str) -> Vec<String> {
    let text: String = s.iter().collect();
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut found = Vec::new();
    for (start, _) in text.match_indices(&format!("{root}::")) {
        if text[..start].chars().next_back().is_some_and(ident) {
            continue;
        }
        let mut path = root.to_string();
        let mut rest = &text[start + root.len()..];
        while let Some(after) = rest.strip_prefix("::") {
            let len = after.find(|c: char| !ident(c)).unwrap_or(after.len());
            if len == 0 {
                break;
            }
            path.push_str("::");
            path.push_str(&after[..len]);
            rest = &after[len..];
        }
        found.push(path);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::unnameable;
    use std::collections::BTreeMap;

    const LISTING: &str = "\
pub mod a
pub mod a::host
pub enum a::host::SendError
pub a::host::SendError::Faulted(a::engine::fault::Fault)
pub a::host::SendError::Rejected(a::host::Rejection)
pub struct a::host::Rejection
pub fn a::host::Rejection::of<T: a::engine::Seal>(&self) -> a::host::SendError where T: a::engine::Bound
impl<T: a::engine::Seal> core::clone::Clone for a::host::Rejection
pub trait a::host::Reads: a::engine::Seal
pub fn a::host::Reads::read(&self) -> <Self as a::engine::Seal>::Out
pub type a::host::Reads::Keys: a::engine::Keys
pub fn a::host::Rejection::with(&self, impl a::engine::Into<a::host::Rejection> + a::engine::Send) -> impl a::engine::Shown
pub fn a::host::Rejection::boxed(&self) -> alloc::boxed::Box<dyn a::engine::Shown>
";

    #[test]
    fn a_path_through_a_module_that_is_not_public_is_unnameable() {
        let found = unnameable(LISTING, "a");
        let found_once = |path: &str| (path.to_string(), 1);
        assert_eq!(
            found,
            BTreeMap::from([found_once("a::engine::Shown"), found_once("a::engine::fault::Fault")])
        );
    }

    #[test]
    fn generics_bounds_impl_traits_projections_and_supertraits_name_nothing_a_user_is_handed() {
        let listing = (LISTING.replace("a::engine::fault::Fault", "a::host::Rejection"))
            .replace("dyn a::engine::Shown", "dyn a::host::Reads");
        assert_eq!(unnameable(&listing, "a"), BTreeMap::new());
    }
}
