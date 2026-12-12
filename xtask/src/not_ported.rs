//! The three lists of what is not ported, each a page `docs/what-is-not-ported.md` links: each
//! phrase a table of `conformance/traced/` or `conformance/upstream.toml` traces a case to is in
//! exactly one of them, which says the case's list.

use crate::{Fallible, root};
use std::fmt;

/// A list of what is not ported.
#[derive(Clone, Copy)]
pub(crate) enum List {
    Planned,
    NotApplicable,
    Idiom,
}

impl List {
    const ALL: [List; 3] = [List::Planned, List::NotApplicable, List::Idiom];

    /// The page that holds the list.
    fn page(self) -> &'static str {
        match self {
            List::Planned => "docs/not-ported-planned.md",
            List::NotApplicable => "docs/not-ported-not-applicable.md",
            List::Idiom => "docs/not-ported-rust-idioms.md",
        }
    }
}

/// The lists' pages, each with its whitespace made single spaces.
pub(crate) struct Lists(Vec<(List, String)>);

impl Lists {
    pub(crate) fn read() -> Fallible<Lists> {
        let mut pages = Vec::new();
        for list in List::ALL {
            pages.push((list, spaced(&std::fs::read_to_string(root()?.join(list.page()))?)));
        }
        Ok(Lists(pages))
    }

    /// The one list that says `phrase`, or what is wrong when none or several do.
    pub(crate) fn of(&self, phrase: &str) -> Result<List, String> {
        let phrase = spaced(phrase);
        let saying: Vec<List> = (self.0.iter())
            .filter(|(_, text)| text.contains(&phrase))
            .map(|(list, _)| *list)
            .collect();
        match saying.as_slice() {
            [list] => Ok(*list),
            [] => Err(format!("no list of what is not ported says {phrase:?}")),
            several => {
                let pages: Vec<&str> = several.iter().map(|list| list.page()).collect();
                Err(format!("{phrase:?} is in {}", pages.join(" and ")))
            }
        }
    }
}

fn spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many of something each list holds.
#[derive(Default)]
pub(crate) struct PerList {
    planned: usize,
    not_applicable: usize,
    idiom: usize,
}

impl PerList {
    pub(crate) fn add(&mut self, list: List) {
        *match list {
            List::Planned => &mut self.planned,
            List::NotApplicable => &mut self.not_applicable,
            List::Idiom => &mut self.idiom,
        } += 1;
    }
}

impl fmt::Display for PerList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let PerList { planned, not_applicable, idiom } = self;
        write!(f, "planned {planned}, not applicable {not_applicable}, idiom {idiom}")
    }
}
