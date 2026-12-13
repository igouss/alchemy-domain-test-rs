//! One rule of a report, how far it holds, and the shortest sequence found that breaks it.

use crate::story::{ScriptStep, Story};
use std::fmt;

use super::super::{Found, RuleId, Unproved};

/// What kind of rule it is: an aggregate's, a decision's, one of the model's, what every model
/// keeps, or what a system behind a driver must keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RuleKind {
    /// What no state may be: an aggregate's, or one a driver's system answers its queries with.
    Invariant,
    /// What no command may do to an aggregate's state.
    Transition,
    /// What no step of a decision may do to the instances it reads, together
    /// (upstream's decision `transitions`).
    DecisionTransition,
    /// True whenever nothing is left to react.
    ModelInvariant,
    /// True of every choice of a few instances, one for each aggregate it
    /// names, no two the same, whenever nothing is left to react (upstream's
    /// `Domain.Relation`).
    Relation,
    /// True once every reaction and scheduled command has run.
    Eventually,
    /// What some sequence of commands must reach.
    Sometimes,
    /// Every model: what each command sets off runs to an end, and no reaction, call or host
    /// callback goes on for ever or fails the run.
    Settles,
    /// Every model: it stops scheduling work, so the clock does not have to move for ever.
    ComesToRest,
    /// Every model: each command sent is one it decides.
    DefinesEveryCommand,
    /// Every model: each call to a stubbed operation has an answer to try.
    AnswersEveryCall,
    /// Every model: no saga run ends in a defect.
    NoSagaDies,
    /// Every model: its code never panics.
    NeverDies,
    /// A driver's system: no command, query or clock move it is given ends in a defect, and no
    /// handler of its driver panics.
    SystemNeverDies,
    /// A driver's system answers every command and probe query as its reference does.
    Conforms,
    /// A driver's reference never dies: a reference that does is not one.
    ReferenceNeverDies,
}

impl fmt::Display for RuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RuleKind::Invariant => "invariant",
            RuleKind::Transition | RuleKind::DecisionTransition => "transition",
            RuleKind::ModelInvariant => "model invariant",
            RuleKind::Relation => "relation",
            RuleKind::Eventually => "eventually",
            RuleKind::Sometimes => "sometimes",
            RuleKind::Settles => "the model settles",
            RuleKind::ComesToRest => "the model comes to rest",
            RuleKind::DefinesEveryCommand => "every command is defined",
            RuleKind::AnswersEveryCall => "every call is answered",
            RuleKind::NoSagaDies => "no saga dies",
            RuleKind::NeverDies => "the model's code never dies",
            RuleKind::SystemNeverDies => "the system never dies",
            RuleKind::Conforms => "the system answers as its reference does",
            RuleKind::ReferenceNeverDies => "the reference never dies",
        })
    }
}

/// How far a rule is known to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A prover proved it for every command, from every state the invariants
    /// allow, and no sequence run breaks it.
    Proved,
    /// No sequence run breaks it.
    Checked,
    /// A sequence breaks it.
    Broken,
    /// No sequence run looked at it.
    Unseen,
    /// A `sometimes`: a sequence reaches it.
    Reached,
    /// A `sometimes`: no sequence run reaches it.
    Unreached,
}

impl Standing {
    /// The mark and the word a report shows it with.
    pub(in crate::verify) fn shown(self) -> (&'static str, &'static str) {
        match self {
            Standing::Proved => ("✓", "proved"),
            Standing::Checked => ("✓", "checked"),
            Standing::Reached => ("✓", "reached"),
            Standing::Broken => ("✗", "broken"),
            Standing::Unseen => ("?", "unseen"),
            Standing::Unreached => ("✗", "unreached"),
        }
    }
}

/// One rule, and how far it is known to hold.
#[derive(Clone, Debug)]
pub struct Rule {
    pub(in crate::verify) id: Option<RuleId>,
    pub(in crate::verify) kind: RuleKind,
    pub(in crate::verify) standing: Standing,
    pub(in crate::verify) seen: usize,
    pub(in crate::verify) breach: Option<Breach>,
    pub(in crate::verify) unproved: Option<Unproved>,
}

impl Rule {
    /// `Account.NeverOverdrawn`, `Bank.NoTransferLeftPending`, or a driver's invariant by its
    /// name; none for what every model or system keeps, which its kind names.
    #[must_use]
    pub fn id(&self) -> Option<&RuleId> {
        self.id.as_ref()
    }

    /// What kind of rule it is: an invariant, a transition, a relation, ...
    #[must_use]
    pub fn kind(&self) -> RuleKind {
        self.kind
    }

    /// How far it is known to hold: proved, checked, broken, ...
    #[must_use]
    pub fn standing(&self) -> Standing {
        self.standing
    }

    /// How many states, steps, sequences or answers it was looked at in.
    #[must_use]
    pub fn seen(&self) -> usize {
        self.seen
    }

    /// For a rule a sequence breaks: the shortest sequence found that does.
    #[must_use]
    pub fn breach(&self) -> Option<&Breach> {
        self.breach.as_ref()
    }

    /// For an aggregate's rule, or a model's, that is not proved: why. A proof starts from any
    /// state the rules allow, so it can fail on states no sequence reaches.
    #[must_use]
    pub fn unproved(&self) -> Option<&Unproved> {
        self.unproved.as_ref()
    }

    /// `Account.NeverOverdrawn (invariant)`, or `the model settles`: how a report names it.
    pub(in crate::verify) fn title(&self) -> String {
        match &self.id {
            Some(id) => format!("{id} ({})", self.kind),
            None => self.kind.to_string(),
        }
    }
}

/// The shortest sequence found that breaks a rule.
#[derive(Clone)]
pub struct Breach {
    detail: String,
    commands: usize,
    found: Found,
    answered: Option<Answered>,
    shown: Shown,
}

/// How a breach shows its sequence: a model's as the steps of a story to paste, a driver's as a
/// story to run.
#[derive(Clone)]
enum Shown {
    Steps(Vec<ScriptStep>),
    Story(Story),
}

impl Breach {
    /// A model's: its sequence as the steps of a story.
    pub(in crate::verify) fn model(
        detail: String,
        commands: usize,
        found: Found,
        steps: Vec<ScriptStep>,
    ) -> Breach {
        Breach { detail, commands, found, answered: None, shown: Shown::Steps(steps) }
    }

    /// A driver's: its sequence as a story to run, and for a divergence, what each side answered.
    pub(in crate::verify) fn driver(
        detail: String,
        commands: usize,
        found: Found,
        answered: Option<Answered>,
        story: Story,
    ) -> Breach {
        Breach { detail, commands, found, answered, shown: Shown::Story(story) }
    }

    /// What was wrong when it broke: the rule's `Err`, the defect.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// How many commands it sends.
    #[must_use]
    pub fn commands(&self) -> usize {
        self.commands
    }

    /// How the sequence was found: by running every one of its length, or by a walk.
    #[must_use]
    pub fn found(&self) -> Found {
        self.found
    }

    /// For a divergence of a driver's system from its reference: what each answered.
    #[must_use]
    pub fn answered(&self) -> Option<&Answered> {
        self.answered.as_ref()
    }

    /// A model's sequence, as the steps of a story to paste into a
    /// [`#[story]`](macro@crate::story::story): none for a driver's.
    #[must_use]
    pub fn script(&self) -> Option<&[ScriptStep]> {
        match &self.shown {
            Shown::Steps(steps) => Some(steps),
            Shown::Story(_) => None,
        }
    }

    /// A driver's sequence, as a story to paste or run: it provides what the verification
    /// provided, sends each command and asserts what the system answered (for a divergence,
    /// what the reference answered), and ends with the step that fails against the system: the
    /// invariant's `holds`, the command or query that died or diverged. None for a model's.
    #[must_use]
    pub fn story(&self) -> Option<&Story> {
        match &self.shown {
            Shown::Story(story) => Some(story),
            Shown::Steps(_) => None,
        }
    }
}

impl fmt::Debug for Breach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("Breach");
        debug
            .field("detail", &self.detail)
            .field("commands", &self.commands)
            .field("found", &self.found)
            .field("answered", &self.answered);
        match &self.shown {
            Shown::Steps(steps) => debug.field("script", steps),
            Shown::Story(story) => debug.field("story", &format_args!("{story}")),
        };
        debug.finish()
    }
}

/// What a driver's system and its reference answered where they diverged, each as the report
/// shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub(in crate::verify) asked: String,
    pub(in crate::verify) system: String,
    pub(in crate::verify) reference: String,
}

impl Answered {
    /// The command, or the query and its input.
    #[must_use]
    pub fn asked(&self) -> &str {
        &self.asked
    }

    /// What the system answered.
    #[must_use]
    pub fn system(&self) -> &str {
        &self.system
    }

    /// What the reference answered.
    #[must_use]
    pub fn reference(&self) -> &str {
        &self.reference
    }
}
