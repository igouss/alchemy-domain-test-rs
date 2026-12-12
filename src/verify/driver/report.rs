//! What a driver verification did: each property it looked for, how far it
//! holds, and the shortest sequence found that breaks it, as a story.

use crate::driver::Driver;
use crate::dynamic::Name;
use crate::story::Story;
use std::fmt;

use super::super::search::{Bounds, Found, Tally};
use super::runs::DriverRuns;

/// What a driver verification looks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property {
    /// An invariant given, by its name.
    Invariant(Name),
    /// No command, query or clock move the system is given ends in a
    /// defect, and no handler of its driver panics.
    NeverDies,
    /// The system answers every command and probe query as its reference does.
    Conforms,
    /// The reference never dies: a reference that does is not one.
    ReferenceNeverDies,
}

/// `NoNegativeCount (invariant)`, `the system never dies`, ...
impl fmt::Display for Property {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Property::Invariant(name) => write!(f, "{name} (invariant)"),
            Property::NeverDies => f.write_str("the system never dies"),
            Property::Conforms => f.write_str("the system answers as its reference does"),
            Property::ReferenceNeverDies => f.write_str("the reference never dies"),
        }
    }
}

/// How far a property is known to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// No sequence run breaks it.
    Checked,
    /// A sequence breaks it.
    Broken,
    /// No sequence ran: nothing looked at it.
    Unseen,
}

/// One property, and how far it is known to hold.
#[derive(Clone, Debug)]
pub struct PropertyReport {
    /// What was looked for: an invariant, that the system never dies, or that it conforms.
    pub property: Property,
    /// How far it is known to hold: checked, broken, or unseen.
    pub held: Held,
    /// How many times it was looked at: an invariant checked, a command or
    /// a query answered, a pair of answers compared.
    pub looked: usize,
    /// For a property a sequence breaks: the shortest sequence found that does.
    pub breach: Option<Breach>,
}

/// The shortest sequence found that breaks a property.
#[derive(Clone)]
pub struct Breach {
    /// What was wrong when it broke: the invariant's `Err`, the defect.
    pub detail: String,
    /// For a divergence: what each side answered.
    pub answered: Option<Answered>,
    /// How many commands it sends.
    pub commands: usize,
    /// How the sequence was found: by running every one of its length, or by a walk.
    pub found: Found,
    /// The sequence as a story, to paste or run: it provides what the
    /// verification provided, sends each command and asserts what the
    /// system answered (for a divergence, what the reference answered),
    /// and ends with the step that fails against the system: the
    /// invariant's `holds`, the command or query that died or diverged.
    pub story: Story,
}

impl fmt::Debug for Breach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Breach")
            .field("detail", &self.detail)
            .field("answered", &self.answered)
            .field("commands", &self.commands)
            .field("found", &self.found)
            .field("story", &format_args!("{}", self.story))
            .finish()
    }
}

/// What the system and its reference answered where they diverged, each
/// as the report shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// The command, or the query and its input.
    pub asked: String,
    /// What the system answered, as the report shows it.
    pub system: String,
    /// What the reference answered, as the report shows it.
    pub reference: String,
}

/// What a driver verification did. It holds each breach's story, whose
/// values are shared, so it stays on the thread it ran on:
///
/// ```compile_fail,E0277
/// fn sent<T: Send>() {}
/// sent::<alchemy_domain_test::verify::DriverReport>();
/// ```
#[derive(Clone, Debug)]
pub struct DriverReport {
    /// Each property, in the order: the invariants as given, the system
    /// never dies, and with a reference, it conforms and the reference
    /// never dies.
    pub properties: Vec<PropertyReport>,
    /// How many sequences were run: every one of up to `searched`
    /// commands, and the walks.
    pub sequences: usize,
    /// The longest length every sequence of which was run.
    pub searched: usize,
    /// How many walks were run, each of up to `walk_length` commands.
    pub walks: usize,
    /// The most commands a walk sends.
    pub walk_length: usize,
    /// The seed of the walks.
    pub seed: u64,
    /// How many more sequences were run to shrink what a walk found.
    pub shrinks: usize,
}

impl fmt::Display for DriverReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for property in &self.properties {
            let (mark, held) = match property.held {
                Held::Checked => ("✓", "checked"),
                Held::Broken => ("✗", "broken"),
                Held::Unseen => ("?", "unseen"),
            };
            writeln!(
                f,
                "  {mark} {}: {held}, looked at {}",
                property.property,
                many(property.looked, "time")
            )?;
        }
        let searched = match self.searched {
            0 => "no length of sequence run in full".to_string(),
            searched => format!("every sequence of up to {}", many(searched, "command")),
        };
        let walks = match self.walks {
            0 => "no walks".to_string(),
            walks => format!(
                "{} of {} (seed {})",
                many(walks, "walk"),
                many(self.walk_length, "command"),
                self.seed
            ),
        };
        write!(f, "  {} run: {searched}, and {walks}", many(self.sequences, "sequence"))?;
        if self.shrinks > 0 {
            write!(f, "; {} more to shrink what the walks found", self.shrinks)?;
        }
        Ok(())
    }
}

impl DriverReport {
    /// What a search did: each property, with the breach kept for it.
    pub(super) fn new<D: Driver, R: Driver>(
        properties: &[Property],
        mut tally: Tally<DriverRuns<'_, D, R>>,
        bounds: &Bounds,
    ) -> DriverReport {
        let properties = (properties.iter().enumerate())
            .map(|(index, property)| {
                let looked = tally.looked.get(&index).copied().unwrap_or(0);
                let breach = tally.kept.remove(&index).map(|(finding, found)| Breach {
                    detail: finding.detail,
                    answered: finding.shown.answered,
                    commands: finding.length,
                    found,
                    story: Story::of(finding.shown.story),
                });
                let held = match (&breach, looked) {
                    (Some(_), _) => Held::Broken,
                    (None, 0) => Held::Unseen,
                    (None, _) => Held::Checked,
                };
                PropertyReport { property: property.clone(), held, looked, breach }
            })
            .collect();
        DriverReport {
            properties,
            sequences: tally.sequences,
            searched: tally.searched,
            walks: tally.walks,
            walk_length: bounds.walk_length,
            seed: bounds.seed,
            shrinks: tally.shrinks,
        }
    }
}

/// How the system is not verified, one line each: each property a sequence
/// breaks, with its story, then what of the check was left undone.
pub(super) fn failures(report: &DriverReport, undone: Vec<String>) -> Vec<String> {
    (report.properties.iter())
        .filter_map(|property| Some(breached(&property.property, property.breach.as_ref()?)))
        .flatten()
        .chain(undone)
        .collect()
}

/// A property broken, and the story that breaks it, as a failure says it.
fn breached(property: &Property, breach: &Breach) -> Vec<String> {
    let mut lines = vec![format!("{property} is broken: {}", breach.detail)];
    if let Some(answered) = &breach.answered {
        lines.push(format!("    the system    {}", answered.system));
        lines.push(format!("    the reference {}", answered.reference));
    }
    let how = match breach.found {
        Found::Searched if breach.commands == 0 => "on a fresh session".to_string(),
        Found::Searched => "every shorter sequence was run".to_string(),
        Found::Walk { walk, commands } => {
            format!("shrunk from the {commands} after which walk {walk} broke it")
        }
    };
    let whose = match property {
        Property::Conforms => ", asserting what the reference answers",
        _ => "",
    };
    lines.push(format!(
        "  The shortest sequence found that breaks it ({}: {how}), as a story{whose}:",
        many(breach.commands, "command")
    ));
    lines.extend(breach.story.to_string().lines().map(|line| format!("    {line}")));
    lines
}

/// `1 command`, `2 commands`.
fn many(count: usize, one: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") }
}
