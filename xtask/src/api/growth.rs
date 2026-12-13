//! Growth: each public enum, struct with a public field and variant with named fields, judged once
//! in `xtask/public-api/growth.toml`: `exhaustive` on purpose, with why, or `non-exhaustive`,
//! with what grows it. The listing's `#[non_exhaustive]` is the verdict, so adding a variant or a
//! field later breaks no user, or was chosen to.

use super::{in_prelude, item, path};
use crate::rules::Found;
use crate::{Fallible, root};
use std::collections::{BTreeMap, BTreeSet};
use toml_edit::DocumentMut;

const TABLE: &str = "xtask/public-api/growth.toml";

/// The verdicts, as the table names them: whether the item is marked `#[non_exhaustive]`.
const VERDICTS: [(&str, bool); 2] = [("exhaustive", false), ("non-exhaustive", true)];

pub(super) fn check(listings: &str, found: &mut Found) -> Fallible<()> {
    found.extend(problems(&judged(listings), &table()?));
    Ok(())
}

/// Whether each item the table judges is to be marked, by its path from its crate's root.
fn table() -> Fallible<BTreeMap<String, bool>> {
    let doc: DocumentMut = std::fs::read_to_string(root()?.join(TABLE))?.parse()?;
    let mut judged = BTreeMap::new();
    for (verdict, marked) in VERDICTS {
        let table = doc.get(verdict).and_then(|item| item.as_table_like());
        let table = table.ok_or_else(|| format!("{TABLE}: no [{verdict}]"))?;
        for (path, why) in table.iter() {
            if why.as_str().is_none_or(str::is_empty) {
                return Err(format!("{TABLE}: {path} has no reason").into());
            }
            if judged.insert(path.to_string(), marked).is_some() {
                return Err(format!("{TABLE}: {path} is judged twice").into());
            }
        }
    }
    Ok(judged)
}

/// Each item a user can build with a literal or match whole, in `listing`, the prelude's left out:
/// whether it is marked `#[non_exhaustive]`, by its path from its crate's root.
fn judged(listing: &str) -> BTreeMap<String, bool> {
    let (mut kinds, mut marks, mut fields) = (BTreeMap::new(), BTreeMap::new(), BTreeSet::new());
    for line in listing.lines() {
        let (attributes, rest) = line.split_at(line.find("pub ").unwrap_or(0));
        let marked = attributes.contains("#[non_exhaustive]");
        if let Some((kind, path)) = item(line) {
            kinds.insert(path.clone(), kind);
            marks.insert(path, marked);
        } else if let Some(member) = rest.strip_prefix("pub ") {
            match member.split_once(": ") {
                Some((field, _)) if !field.contains([' ', '(']) => {
                    fields.insert(field.to_string());
                }
                _ => {
                    marks.insert(path(member), marked);
                }
            }
        }
    }
    let of_kind = |path: &str, kind: &str| kinds.get(path).is_some_and(|k| *k == kind);
    let holders = fields.iter().filter_map(|field| {
        let (holder, _) = field.rsplit_once("::")?;
        let (owner, _) = holder.rsplit_once("::")?;
        (of_kind(holder, "struct") || of_kind(owner, "enum")).then_some(holder)
    });
    let enums = kinds.iter().filter(|(_, kind)| **kind == "enum").map(|(path, _)| path.as_str());
    let judged = enums.chain(holders).filter(|path| !in_prelude(path));
    judged
        .filter_map(|path| {
            let (_, from_root) = path.split_once("::")?;
            Some((from_root.to_string(), *marks.get(path)?))
        })
        .collect()
}

/// What fails: an item the table does not judge, one marked otherwise than judged, and a
/// judgement of what no listing holds.
fn problems(items: &BTreeMap<String, bool>, table: &BTreeMap<String, bool>) -> Found {
    let verdict = |marked: bool| if marked { "non-exhaustive" } else { "exhaustive" };
    let mut found = Found::new();
    for (path, &marked) in items {
        match table.get(path) {
            None => found.push(format!(
                "growth: {path} is not judged: {TABLE} lists it as exhaustive, with why, or as \
                 non-exhaustive, with what grows it"
            )),
            Some(&judged) if judged != marked => found.push(format!(
                "growth: {path} is {} in the API, and judged {} in {TABLE}",
                verdict(marked),
                verdict(judged)
            )),
            Some(_) => {}
        }
    }
    for path in table.keys().filter(|path| !items.contains_key(*path)) {
        found.push(format!("growth: {TABLE} judges {path}, which no listing holds"));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{judged, problems};
    use std::collections::BTreeMap;

    const LISTING: &str = "\
pub mod a
pub mod a::prelude
pub enum a::Kind
pub a::Kind::Plain
#[non_exhaustive] pub enum a::Name
#[non_exhaustive] pub a::Name::Pair
pub a::Name::Pair::left: u8
pub struct a::Point
pub a::Point::x: u8
#[non_exhaustive] pub struct a::Report
pub a::Report::seen: alloc::vec::Vec<core::option::Option<u8>>
pub struct a::Opaque
pub fn a::Opaque::new() -> Self
pub enum a::prelude::Kind
";

    fn of(pairs: &[(&str, bool)]) -> BTreeMap<String, bool> {
        pairs.iter().map(|(path, marked)| (path.to_string(), *marked)).collect()
    }

    #[test]
    fn each_enum_struct_with_a_public_field_and_variant_with_named_fields_is_judged_by_its_mark() {
        let expected = [
            ("Kind", false),
            ("Name", true),
            ("Name::Pair", true),
            ("Point", false),
            ("Report", true),
        ];
        assert_eq!(judged(LISTING), of(&expected));
    }

    #[test]
    fn an_unjudged_item_a_mark_the_table_does_not_say_and_a_stale_judgement_fail() {
        let items = of(&[("Kind", false), ("Name", true), ("Point", false)]);
        let table = of(&[("Name", false), ("Point", false), ("Gone", true)]);
        let found = problems(&items, &table);
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(found[0].starts_with("growth: Kind is not judged"), "{found:#?}");
        assert!(found[1].starts_with("growth: Name is non-exhaustive in the API"), "{found:#?}");
        assert!(found[2].contains("judges Gone, which no listing holds"), "{found:#?}");
    }
}
