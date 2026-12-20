use crate::story::{ScriptStep, story_lines};
use std::fmt;
use std::num::NonZeroUsize;

use super::super::{Found, RuleId};

/// What kind of named hold rule it is.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NamedRuleKind {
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
}

impl From<NamedRuleKind> for RuleKind {
    fn from(kind: NamedRuleKind) -> Self {
        match kind {
            NamedRuleKind::Invariant => RuleKind::Invariant,
            NamedRuleKind::Transition => RuleKind::Transition,
            NamedRuleKind::DecisionTransition => RuleKind::DecisionTransition,
            NamedRuleKind::ModelInvariant => RuleKind::ModelInvariant,
            NamedRuleKind::Relation => RuleKind::Relation,
            NamedRuleKind::Eventually => RuleKind::Eventually,
        }
    }
}

/// A built-in property every model or driver verification holds the system to.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuiltinRule {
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

impl From<BuiltinRule> for RuleKind {
    fn from(rule: BuiltinRule) -> Self {
        match rule {
            BuiltinRule::Settles => RuleKind::Settles,
            BuiltinRule::ComesToRest => RuleKind::ComesToRest,
            BuiltinRule::DefinesEveryCommand => RuleKind::DefinesEveryCommand,
            BuiltinRule::AnswersEveryCall => RuleKind::AnswersEveryCall,
            BuiltinRule::NoSagaDies => RuleKind::NoSagaDies,
            BuiltinRule::NeverDies => RuleKind::NeverDies,
            BuiltinRule::SystemNeverDies => RuleKind::SystemNeverDies,
            BuiltinRule::Conforms => RuleKind::Conforms,
            BuiltinRule::ReferenceNeverDies => RuleKind::ReferenceNeverDies,
        }
    }
}

/// What kind of rule it is.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// How far a rule is known to hold. See [the module's example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Standing {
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
    pub(in crate::verify) fn shown(self) -> (&'static str, &'static str) {
        match self {
            Standing::Checked => ("✓", "checked"),
            Standing::Reached => ("✓", "reached"),
            Standing::Broken => ("✗", "broken"),
            Standing::Unseen => ("?", "unseen"),
            Standing::Unreached => ("✗", "unreached"),
        }
    }
}

/// Which hold rule a [`Rule::Hold`] reports on.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuleSubject {
    /// A named rule declared by the domain or verification.
    Named {
        /// `Account.NeverOverdrawn`, `Bank.NoTransferLeftPending`, or a driver's invariant by its name.
        id: RuleId,
        /// Which kind of named hold rule it is.
        kind: NamedRuleKind,
    },
    /// A built-in property every model or driver is held to.
    Builtin(BuiltinRule),
}

impl RuleSubject {
    /// The rule's id, if it is a named rule.
    #[must_use]
    pub fn id(&self) -> Option<&RuleId> {
        match self {
            RuleSubject::Named { id, .. } => Some(id),
            RuleSubject::Builtin(_) => None,
        }
    }

    /// What kind of rule it is.
    #[must_use]
    pub fn kind(&self) -> RuleKind {
        match self {
            RuleSubject::Named { kind, .. } => RuleKind::from(*kind),
            RuleSubject::Builtin(rule) => RuleKind::from(*rule),
        }
    }
}

/// How a hold rule stood across the verification run.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Debug)]
pub enum HoldOutcome {
    /// Checked at least once, and no sequence broke it.
    Checked {
        /// How many states, steps, sequences or answers it was looked at in.
        seen: NonZeroUsize,
    },
    /// No sequence run looked at it.
    Unseen,
    /// A sequence broke it.
    Broken {
        /// How many states, steps, sequences or answers it was looked at in.
        seen: usize,
        /// The shortest sequence found that breaks it.
        breach: Box<Breach>,
    },
}

impl HoldOutcome {
    pub(in crate::verify) fn from_parts(seen: usize, breach: Option<Breach>) -> Self {
        match (breach, NonZeroUsize::new(seen)) {
            (Some(breach), _) => HoldOutcome::Broken { seen, breach: Box::new(breach) },
            (None, Some(seen)) => HoldOutcome::Checked { seen },
            (None, None) => HoldOutcome::Unseen,
        }
    }
}

/// One rule, and how far it is known to hold. See [the module's example](crate::verify#examples).
#[derive(Clone, Debug)]
pub enum Rule {
    /// A rule that must always hold (named or built-in).
    Hold {
        /// Which rule was checked.
        subject: RuleSubject,
        /// Whether it held, was unseen, or broke.
        outcome: HoldOutcome,
    },
    /// A `sometimes` rule that at least one sequence must reach.
    Sometimes {
        /// The rule's id.
        id: RuleId,
        /// How many times a sequence reached it.
        reached: usize,
    },
}

impl Rule {
    pub(in crate::verify) fn named(
        id: RuleId,
        kind: NamedRuleKind,
        seen: usize,
        breach: Option<Breach>,
    ) -> Self {
        Rule::Hold {
            subject: RuleSubject::Named { id, kind },
            outcome: HoldOutcome::from_parts(seen, breach),
        }
    }

    pub(in crate::verify) fn builtin(
        rule: BuiltinRule,
        seen: usize,
        breach: Option<Breach>,
    ) -> Self {
        Rule::Hold {
            subject: RuleSubject::Builtin(rule),
            outcome: HoldOutcome::from_parts(seen, breach),
        }
    }

    pub(in crate::verify) fn sometimes(id: RuleId, reached: usize) -> Self {
        Rule::Sometimes { id, reached }
    }

    /// `Account.NeverOverdrawn`, `Bank.NoTransferLeftPending`, or a driver's invariant by its
    /// name; none for what every model or system keeps, which its kind names.
    #[must_use]
    pub fn id(&self) -> Option<&RuleId> {
        match self {
            Rule::Hold { subject, .. } => subject.id(),
            Rule::Sometimes { id, .. } => Some(id),
        }
    }

    /// What kind of rule it is.
    #[must_use]
    pub fn kind(&self) -> RuleKind {
        match self {
            Rule::Hold { subject, .. } => subject.kind(),
            Rule::Sometimes { .. } => RuleKind::Sometimes,
        }
    }

    /// How far it is known to hold.
    #[must_use]
    pub fn standing(&self) -> Standing {
        match self {
            Rule::Hold { outcome: HoldOutcome::Checked { .. }, .. } => Standing::Checked,
            Rule::Hold { outcome: HoldOutcome::Unseen, .. } => Standing::Unseen,
            Rule::Hold { outcome: HoldOutcome::Broken { .. }, .. } => Standing::Broken,
            Rule::Sometimes { reached: 0, .. } => Standing::Unreached,
            Rule::Sometimes { .. } => Standing::Reached,
        }
    }

    /// How many states, steps, sequences or answers it was looked at in.
    #[must_use]
    pub fn seen(&self) -> usize {
        match self {
            Rule::Hold { outcome: HoldOutcome::Checked { seen }, .. } => seen.get(),
            Rule::Hold { outcome: HoldOutcome::Unseen, .. } => 0,
            Rule::Hold { outcome: HoldOutcome::Broken { seen, .. }, .. } => *seen,
            Rule::Sometimes { reached, .. } => *reached,
        }
    }

    /// For a rule a sequence breaks: the shortest sequence found that does.
    #[must_use]
    pub fn breach(&self) -> Option<&Breach> {
        match self {
            Rule::Hold { outcome: HoldOutcome::Broken { breach, .. }, .. } => Some(breach),
            _ => None,
        }
    }

    pub(in crate::verify) fn title(&self) -> String {
        match self.id() {
            Some(id) => format!("{id} ({})", self.kind()),
            None => self.kind().to_string(),
        }
    }
}

/// The shortest sequence found that breaks a rule.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Debug)]
pub struct Breach {
    detail: String,
    commands: usize,
    found: Found,
    sequence: Sequence,
}

impl Breach {
    pub(in crate::verify) fn model(
        detail: String,
        commands: usize,
        found: Found,
        steps: Vec<ScriptStep>,
        out_of_order: bool,
    ) -> Breach {
        Breach { detail, commands, found, sequence: Sequence::Model { steps, out_of_order } }
    }

    pub(in crate::verify) fn ran_out_of_order(&self) -> bool {
        self.sequence.out_of_order()
    }

    /// Whether a policy handled its event again in the sequence, which its story, pasted, does not.
    pub(in crate::verify) fn redelivered(&self) -> bool {
        (self.sequence.steps().iter()).any(|step| matches!(step, ScriptStep::Redelivered(_)))
    }

    pub(in crate::verify) fn driver(
        detail: String,
        commands: usize,
        found: Found,
        answered: Option<Answered>,
        steps: Vec<ScriptStep>,
    ) -> Breach {
        Breach { detail, commands, found, sequence: Sequence::Driver { steps, answered } }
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
        self.sequence.answered()
    }

    /// The sequence, as the steps of a story that does it again.
    #[must_use]
    pub fn sequence(&self) -> &Sequence {
        &self.sequence
    }
}

/// The shortest sequence found that breaks a rule, as the steps of a story to paste into a
/// [`#[story]`](macro@crate::story) and run. Its `Display` is that story, as a report
/// prints it: `Story::new()`, then each step. See [the module's example](crate::verify#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sequence {
    /// A model's: on the model in memory, it sends each command, answers each call, and asserts
    /// what each set off, up to where the rule breaks.
    Model {
        /// The steps of the story, in order.
        steps: Vec<ScriptStep>,
        /// Whether the sequence ran a reaction behind one that was ready before
        /// it, which its story, pasted, does not.
        out_of_order: bool,
    },
    /// A driver's: it provides what the verification provided, sends each command and asserts
    /// what the system answered (for a divergence, what the reference answered), and ends with
    /// the step that fails against the system: the invariant's `holds_as_provided`, the command
    /// or query that died or diverged.
    Driver {
        /// The steps of the story, in order.
        steps: Vec<ScriptStep>,
        /// For a divergence of a driver's system from its reference: what each answered.
        answered: Option<Answered>,
    },
}

impl Sequence {
    /// Its steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[ScriptStep] {
        match self {
            Sequence::Model { steps, .. } | Sequence::Driver { steps, .. } => steps,
        }
    }

    /// Whether a model sequence ran a reaction behind one that was ready before it.
    #[must_use]
    pub fn out_of_order(&self) -> bool {
        match self {
            Sequence::Model { out_of_order, .. } => *out_of_order,
            Sequence::Driver { .. } => false,
        }
    }

    /// For a divergence of a driver's system from its reference: what each answered.
    #[must_use]
    pub fn answered(&self) -> Option<&Answered> {
        match self {
            Sequence::Driver { answered, .. } => answered.as_ref(),
            Sequence::Model { .. } => None,
        }
    }
}

impl fmt::Display for Sequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, line) in story_lines(self.steps(), "").enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            f.write_str(&line)?;
        }
        Ok(())
    }
}

/// What a driver's system and its reference answered where they diverged, each as the report
/// shows it. See [`OfDriver`'s example](crate::verify::OfDriver#examples).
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
