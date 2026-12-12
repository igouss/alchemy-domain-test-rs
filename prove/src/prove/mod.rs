//! The obligations: per command, whether it is ever accepted, where it
//! dies, and whether the state it leaves is one its type allows; per rule
//! and command, whether the rule survives the command from any state the
//! invariants allow. They run the library's own `decide`, `evolve`
//! and rules.

mod command;
mod confirm;

use crate::explore::{self, Limits, Summary};
use crate::meaning;
use alchemy_domain_test::aggregate::{
    Aggregate, Command, Cx, Handles, Invariant, Step, StepInputs, Transition,
};
use alchemy_domain_test::dynamic::ServiceKey;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::symbolic::{Symbolic, choose};
use alchemy_domain_test::time::Timestamp;
use alchemy_domain_test::verify::prover::{
    CommandProof, Comparison, ContextType, ContextValue, Counterexample, Death,
    EachSymbolicCommand, Fits, Meaning, Proof, Proven, Prover, Row, RuleProof, SymbolicCommands,
    Verdict,
};
use alchemy_domain_test::verify::{Action, RuleKind};
use std::any::{Any, TypeId};
use std::fmt;
use std::rc::Rc;
use std::time::Instant;

use command::explore_command;
pub(crate) use command::{clock, decide_cx, sent};

/// The latest time the clock reads in a proof: 2100-01-01T00:00:00Z, as
/// upstream's prover has it.
const LATEST: Timestamp = Timestamp::from_millis(4_102_444_800_000);

/// What a proof takes for granted, as its report says.
const ASSUMPTIONS: [&str; 4] = [
    "the clock reads any time from 1970-01-01T00:00:00Z to 2100-01-01T00:00:00Z, one per command: decide's cx.now() and every event's envelope.at(); it is not ordered after the times the state holds",
    "a time in a command or context is any time Timestamp::parse reads, from year 0000 to 9999; a time in a state too, which each command is proved to keep (the state stays one its type allows)",
    "decide's cx.command_id() is any id, and its cx.version() any version from 0; each event's envelope is Aggregate/proof, its number on the stream from 1, and command id \"proof\", committed at the clock's time",
    "a request context decide or a transition reads is absent or any value of its type, for each .context::<T>(), and any value for each .provided::<T>(); one not declared is absent",
];

/// Proves an aggregate's invariants and transitions against every command
/// it lists in `Aggregate::Commands`, with the library's own traits:
/// `Handles::decide`, `Aggregate::evolve`, `invariants()` and
/// `transitions()`. The state and each listed command are `Symbolic`.
///
/// ```
/// # use alchemy_domain_prove::Prove;
/// # use bank_domain::{Account, CurrentActor};
/// let proof = Prove::new(Account)
///     .context::<CurrentActor>()
///     .run();
/// // No withdrawal overdraws an account, whatever its state and amount ...
/// assert!(proof.verdict("NeverOverdrawn", "WithdrawMoney").unwrap().is_proved());
/// // ... and, an amount never being negative, no deposit does.
/// assert!(proof.verdict("NeverOverdrawn", "DepositMoney").unwrap().is_proved());
/// // Or, in a verification: Verify::new(&InMemory::new(bank())).prove(Prove::new(Account)...)
/// ```
#[must_use = "nothing is proved until it is run"]
pub struct Prove<A: Aggregate> {
    commands: Vec<Entry<A>>,
    contexts: Vec<Context>,
    limits: Limits,
}

impl<A: Aggregate> fmt::Debug for Prove<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prove")
            .field("commands", &self.commands.iter().map(|entry| entry.name).collect::<Vec<_>>())
            .field("contexts", &self.contexts.iter().map(|context| context.of).collect::<Vec<_>>())
            .field("limits", &self.limits)
            .finish()
    }
}

/// A command the aggregate lists: its name, its obligations, and, for a
/// rule a lock reads, a fresh one and what `decide` records for it.
pub(crate) struct Entry<A: Aggregate> {
    name: &'static str,
    pub(crate) id: TypeId,
    explore: fn(&Plan<'_, A>, Rule<'_, A>) -> Explored,
    pub(crate) fresh: fn(&str) -> Box<dyn Shown>,
    pub(crate) decide: Decide<A>,
}

/// What `decide` records for a command an entry's `fresh` made, from a
/// state: none when it rejects it.
pub(crate) type Decide<A> =
    fn(&<A as Aggregate>::State, &dyn Any, &Cx<'_>) -> Option<Vec<<A as Aggregate>::Event>>;

/// A value as a proof makes it and a report shows it.
pub(crate) trait Shown: Any + fmt::Debug {}

impl<T: Any + fmt::Debug> Shown for T {}

/// A fresh `T`, named `name`.
fn fresh<T: Symbolic + fmt::Debug + 'static>(name: &str) -> Box<dyn Shown> {
    Box::new(T::fresh(name))
}

/// An entry's `Decide`, for a `C`.
fn decided<A: Handles<C>, C: Command>(
    state: &A::State,
    command: &dyn Any,
    cx: &Cx<'_>,
) -> Option<Vec<A::Event>> {
    A::decide(state, command.downcast_ref()?, cx).ok()
}

/// Collects an entry for each command `A::Commands` lists, in the order listed.
struct Entries<A: Aggregate>(Vec<Entry<A>>);

impl<A: Aggregate> EachSymbolicCommand<A> for Entries<A>
where
    A::State: Symbolic,
{
    fn command<C: Command + Symbolic>(&mut self)
    where
        A: Handles<C>,
    {
        self.0.push(Entry {
            name: C::NAME,
            id: TypeId::of::<C>(),
            explore: explore_command::<A, C>,
            fresh: fresh::<C>,
            decide: decided::<A, C>,
        });
    }
}

/// A request context `decide` or a transition may read: absent, or any value.
pub(crate) struct Context {
    pub(crate) of: ContextType,
    pub(crate) key: ServiceKey,
    /// Whether every command is sent with it, so that it is never absent.
    always: bool,
    /// The services with a fresh one added.
    with: fn(&str, Services) -> Services,
    /// The same, and the value as a report shows it.
    with_shown: fn(&str, Services) -> (Services, String),
    /// A fresh one alone.
    alone: fn(&str) -> Rc<dyn Shown>,
}

impl Context {
    /// The name its fresh values' symbols are named after: `cx.CurrentActor`.
    pub(crate) fn symbol(&self) -> String {
        format!("cx.{}", self.of.name)
    }

    /// Whether the path has it: always, or as the solver chooses.
    fn present(&self) -> bool {
        self.always || choose(2) == 1
    }

    /// The services with the context added, fresh, or not.
    pub(crate) fn fresh(&self, services: Services) -> Services {
        if self.present() { (self.with)(&self.symbol(), services) } else { services }
    }

    /// The same, and the value as a report shows it: for a counterexample's concrete run.
    pub(crate) fn shown(&self, services: Services) -> (Services, ContextValue) {
        if !self.present() {
            return (services, ContextValue { name: self.of.name, value: None });
        }
        let (services, value) = (self.with_shown)(&self.symbol(), services);
        (services, ContextValue { name: self.of.name, value: Some(value) })
    }

    /// The context alone, fresh, or absent: for a rule a lock reads.
    pub(crate) fn alone(&self) -> Option<Rc<dyn Shown>> {
        self.present().then(|| (self.alone)(&self.symbol()))
    }
}

struct Plan<'a, A: Aggregate> {
    invariants: &'a [Invariant<A::State>],
    contexts: &'a [Context],
    limits: Limits,
}

enum Rule<'a, A: Aggregate> {
    /// No rule: the command's own obligations (accepted, dies).
    None,
    /// The state the command leaves is one its type allows
    /// (`Symbolic::allowed`), as every state a proof starts from is.
    Fits,
    Invariant(&'a Invariant<A::State>),
    Transition(&'a Transition<A>),
}

impl<A: Aggregate> Clone for Rule<'_, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<A: Aggregate> Copy for Rule<'_, A> {}

impl<A: Aggregate> Rule<'_, A>
where
    A::State: Symbolic,
{
    /// Whether the rule holds of the step from `before` to `after`, taken with `taken`.
    fn holds(&self, before: &A::State, after: &A::State, taken: &dyn StepInputs<A::Event>) -> bool {
        match self {
            Rule::None => true,
            Rule::Fits => after.allowed(),
            Rule::Invariant(rule) => (rule.holds)(after),
            Rule::Transition(rule) => (rule.holds)(&Step::new(before, after, taken)),
        }
    }
}

impl<A: Aggregate> Prove<A>
where
    A::State: Symbolic,
    A::Commands: SymbolicCommands<A>,
{
    /// A proof of every command the aggregate lists: `Prove::new(Account)`.
    pub fn new(_: A) -> Self {
        let mut commands = Entries(Vec::new());
        A::Commands::each_symbolic(&mut commands);
        Prove { commands: commands.0, contexts: Vec::new(), limits: Limits::default() }
    }

    /// A request context `decide` may read with `cx.get::<T>()`, and a
    /// transition with `step.get::<T>()`: each proof takes it absent and any value.
    pub fn context<T: Symbolic + fmt::Debug + 'static>(self) -> Self {
        self.declare::<T>(false)
    }

    /// A request context every command is sent with, as upstream's command
    /// middleware `provides` one: each proof takes it as any value, never absent.
    pub fn provided<T: Symbolic + fmt::Debug + 'static>(self) -> Self {
        self.declare::<T>(true)
    }

    fn declare<T: Symbolic + fmt::Debug + 'static>(mut self, always: bool) -> Self {
        fn with<T: Symbolic + 'static>(name: &str, services: Services) -> Services {
            services.with(T::fresh(name))
        }
        fn with_shown<T: Symbolic + fmt::Debug + 'static>(
            name: &str,
            services: Services,
        ) -> (Services, String) {
            let value = T::fresh(name);
            let shown = format!("{value:?}");
            (services.with(value), shown)
        }
        self.contexts.push(Context {
            of: ContextType::of::<T>(),
            key: ServiceKey::of::<T>(),
            always,
            with: with::<T>,
            with_shown: with_shown::<T>,
            alone: |name| Rc::new(T::fresh(name)),
        });
        self
    }

    /// What a lock reads the rules with: the commands and contexts a fresh step is made of.
    fn reading(&self) -> meaning::Reading<'_, A> {
        meaning::Reading { commands: &self.commands, contexts: &self.contexts, limits: self.limits }
    }

    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The longest `Vec` a fresh value holds. Default 3.
    pub fn vec_bound(mut self, bound: usize) -> Self {
        self.limits.vec_bound = bound;
        self
    }

    /// The most paths per obligation before the verdict is `Unknown`. Default 2000.
    pub fn max_paths(mut self, paths: usize) -> Self {
        self.limits.max_paths = paths;
        self
    }

    /// Prove every obligation on this thread.
    #[must_use]
    pub fn run(&self) -> Proof {
        self.proven().proof
    }

    /// The proof, and the command of each counterexample confirmed.
    fn proven(&self) -> Proven {
        let started = Instant::now();
        let invariants = A::invariants();
        let transitions = A::transitions();
        let plan = Plan { invariants: &invariants, contexts: &self.contexts, limits: self.limits };

        let initial = invariants
            .iter()
            .map(|rule| explore::quietly(|| (rule.holds)(&A::State::default())).unwrap_or(false))
            .collect::<Vec<_>>();

        let commands = self
            .commands
            .iter()
            .map(|entry| {
                let t = Instant::now();
                let explored = (entry.explore)(&plan, Rule::None);
                CommandProof {
                    command: entry.name,
                    id: entry.id,
                    paths: explored.summary.paths,
                    accepted: explored.accepted,
                    dies: explored.death,
                    not_translated: explored.not_translated.map(|u| u.to_string()),
                    incomplete: explored.summary.incomplete,
                    elapsed: t.elapsed(),
                }
            })
            .collect();

        let mut counterexamples = Vec::new();
        let fits = Fits {
            initial: explore::quietly(|| A::State::default().allowed()).unwrap_or(false),
            commands: self.rows(&plan, Rule::Fits, &mut counterexamples),
        };
        let mut rules = Vec::new();
        for (i, rule) in invariants.iter().enumerate() {
            rules.push(RuleProof {
                name: rule.name,
                kind: RuleKind::Invariant,
                initial: Some(initial[i]),
                commands: self.rows(&plan, Rule::Invariant(rule), &mut counterexamples),
            });
        }
        for rule in &transitions {
            rules.push(RuleProof {
                name: rule.name,
                kind: RuleKind::Transition,
                initial: None,
                commands: self.rows(&plan, Rule::Transition(rule), &mut counterexamples),
            });
        }
        Proven {
            proof: Proof {
                aggregate: A::NAME,
                commands,
                fits,
                rules,
                contexts: self.contexts.iter().map(|c| c.of).collect(),
                assumptions: ASSUMPTIONS.iter().map(ToString::to_string).collect(),
                elapsed: started.elapsed(),
            },
            counterexamples,
        }
    }

    /// Each command's row for the rule; the command of a counterexample goes to `counterexamples`.
    fn rows(
        &self,
        plan: &Plan<'_, A>,
        rule: Rule<'_, A>,
        counterexamples: &mut Vec<Action>,
    ) -> Vec<Row> {
        self.commands
            .iter()
            .map(|entry| {
                let t = Instant::now();
                let mut explored = (entry.explore)(plan, rule);
                counterexamples.extend(explored.counterexample.take());
                Row {
                    command: entry.name,
                    id: entry.id,
                    paths: explored.summary.paths,
                    verdict: explored.verdict(plan.limits),
                    elapsed: t.elapsed(),
                }
            })
            .collect()
    }
}

impl<A: Aggregate> Prover for Prove<A>
where
    A::State: Symbolic,
    A::Commands: SymbolicCommands<A>,
{
    fn aggregate(&self) -> &'static str {
        A::NAME
    }

    fn prove(&self) -> Proven {
        self.proven()
    }

    fn meanings(&self) -> Vec<(&'static str, Meaning)> {
        meaning::meanings(&self.reading())
    }

    fn compare(&self, rule: &str, locked: &str) -> Comparison {
        meaning::compare(&self.reading(), rule, locked)
    }
}

/// Whether a rule holds, a rule that panics being broken. The explorer's own
/// signals pass through.
pub(crate) fn checked(rule: impl FnOnce() -> bool) -> bool {
    match explore::quietly(rule) {
        Ok(holds) => holds,
        Err(payload) if explore::is_control(&*payload) => std::panic::resume_unwind(payload),
        Err(_) => false,
    }
}

/// What one exploration found.
#[derive(Default)]
struct Explored {
    summary: Summary,
    violated: Option<Counterexample>,
    /// The violating command, for a search to send.
    counterexample: Option<Action>,
    unconfirmed: Option<String>,
    not_translated: Option<explore::Unsupported>,
    /// Something kept the verdict from being decided: a path with no model, an invariant that dies.
    unknown: Option<String>,
    accepted: Option<bool>,
    death: Option<Death>,
}

impl Explored {
    fn verdict(self, limits: Limits) -> Verdict {
        if let Some(counterexample) = self.violated {
            Verdict::Violated(Box::new(counterexample))
        } else if let Some(reason) = self.summary.misread {
            Verdict::Misread(reason)
        } else if let Some(unsupported) = self.not_translated {
            Verdict::NotTranslated { at: unsupported.at, reason: unsupported.what }
        } else if let Some(reason) =
            self.unknown.or(self.summary.incomplete).or(self.summary.unknown)
        {
            Verdict::Unknown(reason)
        } else if let Some(reason) = self.unconfirmed {
            Verdict::Unconfirmed(reason)
        } else if self.summary.bounded {
            Verdict::Bounded(format!("no list of up to {} items breaks it", limits.vec_bound))
        } else {
            Verdict::Proved
        }
    }
}
