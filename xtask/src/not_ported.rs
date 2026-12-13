//! The three lists of what is not ported, each a page `docs/what-is-not-ported.md` links: each
//! phrase a table of `conformance/traced/` or `conformance/upstream.toml` traces a case to is in
//! exactly one of them, which says the case's list. The planned page is in steps, each a section
//! whose heading names it (`### P3: Reads that catch up`): a planned phrase is in exactly one.

use crate::{Fallible, root};
use std::collections::BTreeMap;
use std::fmt;

/// A list of what is not ported; a planned case's, with the step of the plan that ports it.
#[derive(Clone)]
pub(crate) enum List {
    Planned(Step),
    NotApplicable,
    Idiom,
}

/// A step of the plan: its place on the planned page, and its name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Step {
    at: usize,
    name: String,
}

const PLANNED: &str = "docs/not-ported-planned.md";
const NOT_APPLICABLE: &str = "docs/not-ported-not-applicable.md";
const IDIOM: &str = "docs/not-ported-rust-idioms.md";

/// The lists' pages, each with its whitespace made single spaces; and the planned page's sections,
/// each with the step its heading names (none for the text before the first, or a heading that
/// names none).
pub(crate) struct Lists {
    pages: Vec<(&'static str, String)>,
    sections: Vec<(Option<Step>, String)>,
}

impl Lists {
    pub(crate) fn read() -> Fallible<Lists> {
        let mut pages = Vec::new();
        for page in [PLANNED, NOT_APPLICABLE, IDIOM] {
            pages.push((page, std::fs::read_to_string(root()?.join(page))?));
        }
        let sections = sections(&pages[0].1);
        let pages = pages.into_iter().map(|(page, text)| (page, spaced(&text))).collect();
        Ok(Lists { pages, sections })
    }

    /// The one list that says `phrase`, or what is wrong when none or several do, or when the
    /// planned page says it in no step or in several.
    pub(crate) fn of(&self, phrase: &str) -> Result<List, Unlisted> {
        let phrase = spaced(phrase);
        let saying: Vec<&str> = (self.pages.iter())
            .filter(|(_, text)| text.contains(&phrase))
            .map(|(page, _)| *page)
            .collect();
        match saying.as_slice() {
            [PLANNED] => self.step_of(phrase).map(List::Planned),
            [NOT_APPLICABLE] => Ok(List::NotApplicable),
            [_] => Ok(List::Idiom),
            [] => Err(Unlisted::Unsaid(phrase)),
            several => Err(Unlisted::OnPages(phrase, several.join(" and "))),
        }
    }

    fn step_of(&self, phrase: String) -> Result<Step, Unlisted> {
        let steps: Vec<&Option<Step>> = (self.sections.iter())
            .filter(|(_, text)| text.contains(&phrase))
            .map(|(step, _)| step)
            .collect();
        match steps.as_slice() {
            [Some(step)] => Ok(step.clone()),
            [] | [None] => Err(Unlisted::InNoStep(phrase)),
            several => {
                let names: Vec<&str> = several
                    .iter()
                    .map(|step| step.as_ref().map_or("none", |s| s.name.as_str()))
                    .collect();
                Err(Unlisted::InSteps(phrase, names.join(" and ")))
            }
        }
    }
}

/// Why no one list says a phrase, or the planned page says it in no one step: the phrase, and the
/// pages or the steps that say it.
pub(crate) enum Unlisted {
    Unsaid(String),
    OnPages(String, String),
    InNoStep(String),
    InSteps(String, String),
}

impl fmt::Display for Unlisted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unlisted::Unsaid(phrase) => write!(f, "no list of what is not ported says {phrase:?}"),
            Unlisted::OnPages(phrase, pages) => write!(f, "{phrase:?} is in {pages}"),
            Unlisted::InNoStep(phrase) => write!(f, "{phrase:?} is in no step of {PLANNED}"),
            Unlisted::InSteps(phrase, steps) => {
                write!(f, "{phrase:?} is in the steps {steps} of {PLANNED}")
            }
        }
    }
}

/// The sections of a page, each from a `### ` heading to the next, and the text before the first:
/// each with the step its heading names before a `:`, the sections of one step sharing its place.
fn sections(page: &str) -> Vec<(Option<Step>, String)> {
    let mut sections: Vec<(Option<Step>, String)> = vec![(None, String::new())];
    for line in page.lines() {
        if let Some(heading) = line.strip_prefix("### ") {
            let name = heading.split_once(':').map(|(name, _)| name.trim());
            let step = name.filter(|name| !name.is_empty()).map(|name| {
                let earlier = sections.iter().filter_map(|(step, _)| step.as_ref());
                let at = earlier.clone().find(|step| step.name == name).map_or_else(
                    || earlier.map(|step| step.at + 1).max().unwrap_or(0),
                    |step| step.at,
                );
                Step { at, name: name.to_string() }
            });
            sections.push((step, String::new()));
        }
        if let Some((_, text)) = sections.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    sections.into_iter().map(|(step, text)| (step, spaced(&text))).collect()
}

fn spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many of something each list holds, the planned by step.
#[derive(Default)]
pub(crate) struct PerList {
    planned: BTreeMap<Step, usize>,
    not_applicable: usize,
    idiom: usize,
}

impl PerList {
    pub(crate) fn add(&mut self, list: List) {
        *match list {
            List::Planned(step) => self.planned.entry(step).or_default(),
            List::NotApplicable => &mut self.not_applicable,
            List::Idiom => &mut self.idiom,
        } += 1;
    }
}

impl fmt::Display for PerList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let PerList { planned, not_applicable, idiom } = self;
        write!(f, "planned {}", planned.values().sum::<usize>())?;
        if !planned.is_empty() {
            let steps: Vec<String> =
                planned.iter().map(|(step, count)| format!("{} {count}", step.name)).collect();
            write!(f, " ({})", steps.join(", "))?;
        }
        write!(f, ", not applicable {not_applicable}, idiom {idiom}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "Up\n\n## Planned\n\nThe intro says waits.\n\n### P3: Reads that catch up\n\n\
        - `atLeast` waits\n  for a cursor.\n\n### P-predict: A client's prediction\n\n\
        Predicts.\n\n### A heading with no step\n\nUnplanned.\n\n### P3: More reads\n\nCaught up.\n";

    fn lists() -> Lists {
        let pages = vec![(PLANNED, spaced(PAGE)), (NOT_APPLICABLE, String::new())];
        Lists { pages, sections: sections(PAGE) }
    }

    /// The step a phrase is planned in, or why it is in none.
    fn step(phrase: &str) -> String {
        match lists().of(phrase) {
            Ok(List::Planned(step)) => format!("{} at {}", step.name, step.at),
            Ok(_) => "not planned".to_string(),
            Err(unlisted) => unlisted.to_string(),
        }
    }

    #[test]
    fn a_planned_phrase_is_in_the_step_its_section_heading_names() {
        assert_eq!(step("`atLeast` waits for a cursor"), "P3 at 0");
        assert_eq!(step("Predicts."), "P-predict at 1");
        assert_eq!(step("Caught up."), "P3 at 0");
    }

    #[test]
    fn a_planned_phrase_in_no_step_or_in_two_is_refused() {
        let page = "docs/not-ported-planned.md";
        assert_eq!(step("The intro"), format!("\"The intro\" is in no step of {page}"));
        assert_eq!(step("Unplanned."), format!("\"Unplanned.\" is in no step of {page}"));
        assert_eq!(step("waits"), format!("\"waits\" is in the steps none and P3 of {page}"));
    }

    #[test]
    fn the_planned_count_names_each_step_in_the_order_of_the_page() {
        let mut counts = PerList::default();
        for phrase in ["Predicts.", "`atLeast` waits", "Caught up.", "Predicts."] {
            counts.add(lists().of(phrase).unwrap_or(List::Idiom));
        }
        counts.add(List::NotApplicable);
        assert_eq!(counts.to_string(), "planned 4 (P3 2, P-predict 2), not applicable 1, idiom 0");
    }
}
