//! The obligations: per command, whether it is ever accepted, where it
//! dies, and whether the state it leaves is one its type allows; per rule
//! and command, whether the rule survives the command from any state the
//! invariants allow. They run the library's own `decide`, `evolve`
//! and rules.

mod command;
mod confirm;

use crate::explore::{self, Limits, Summary};
use crate::meaning;
use alchemy_domain_test::aggregate::{Aggregate, Command, Handles, Invariant, Transition};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::symbolic::{Symbolic, choose};
use alchemy_domain_test::time::Timestamp;
use alchemy_domain_test::verify::prover::{
    CommandProof, Comparison, ContextType, ContextValue, Counterexample, Death,
    EachSymbolicCommand, Fits, Meaning, Proof, Proven, Prover, Row, RuleProof, SymbolicCommands,
    Verdict,
};
use alchemy_domain_test::verify::{Action, RuleKind};
use std::any::TypeId;
use std::fmt;
use std::time::Instant;

use command::explore_command;

/// The latest time the clock reads in a proof: 2100-01-01T00:00:00Z, as
/// upstream's prover has it.
const LATEST: Timestamp = Timestamp::from_millis(4_102_444_800_000);

/// What a proof takes for granted, as its report says.
const ASSUMPTIONS: [&str; 4] = [
    "the clock reads any time from 1970-01-01T00:00:00Z to 2100-01-01T00:00:00Z, one per command: decide's cx.now() and every event's envelope.at(); it is not ordered after the times the state holds",
    "a time in a command or context is any time Timestamp::parse reads, from year 0000 to 9999; a time in a state too, which each command is proved to keep (the state stays one its type allows)",
    "decide's cx.command_id() is any id, and its cx.version() any version from 0; each event's envelope is Aggregate/proof, its number on the stream from 1, and command id \"proof\", committed at the clock's time",
    "a request context decide reads is absent or any value of its type, for each .context::<T>(); one not declared is absent",
];

/// Proves an aggregate's invariants and transitions against every command
/// it lists in `Aggregate::Commands`, with the library's own traits:
/// `Handles::decide`, `Aggregate::evolve`, `invariants()` and
/// `transitions()`. The state and each listed command are `Symbolic`.
///
/// ```
/// # use alchemy_domain_prove::Prove;
/// # use bank_domain::{Account, CurrentActor};
/// let proof = Prove::<Account>::new()
///     .context::<CurrentActor>()
///     .run();
/// // No withdrawal overdraws an account, whatever its state and amount ...
/// assert!(proof.verdict("NeverOverdrawn", "WithdrawMoney").unwrap().is_proved());
/// // ... but a deposit of a negative amount does.
/// assert!(!proof.verdict("NeverOverdrawn", "DepositMoney").unwrap().is_proved());
/// // Or, in a verification: Verify::new(&story).prove(Prove::<Account>::new()...)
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
            .field(
                "commands",
                &self
                    .commands
                    .iter()
                    .map(|entry| entry.name)
                    .collect::<Vec<_>>(),
            )
            .field(
                "contexts",
                &self
                    .contexts
                    .iter()
                    .map(|context| context.of)
                    .collect::<Vec<_>>(),
            )
            .field("limits", &self.limits)
            .finish()
    }
}

/// A command the aggregate lists: its name, and its obligations.
struct Entry<A: Aggregate> {
    name: &'static str,
    id: TypeId,
    explore: fn(&Plan<'_, A>, Rule<'_, A::State>) -> Explored,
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
        });
    }
}

/// A request context `decide` may read: absent, or any value.
struct Context {
    of: ContextType,
    /// The services with the context added, fresh, or not.
    fresh: fn(&str, Services) -> Services,
    /// The same, and the value as a report shows it: for a counterexample's concrete run.
    shown: fn(&str, Services) -> (Services, ContextValue),
}

struct Plan<'a, A: Aggregate> {
    invariants: &'a [Invariant<A::State>],
    contexts: &'a [Context],
    limits: Limits,
}

enum Rule<'a, S> {
    /// No rule: the command's own obligations (accepted, dies).
    None,
    /// The state the command leaves is one its type allows
    /// (`Symbolic::allowed`), as every state a proof starts from is.
    Fits,
    Invariant(&'a Invariant<S>),
    Transition(&'a Transition<S>),
}

impl<S> Clone for Rule<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Copy for Rule<'_, S> {}

impl<S: Symbolic> Rule<'_, S> {
    fn holds(&self, before: &S, after: &S) -> bool {
        match self {
            Rule::None => true,
            Rule::Fits => after.allowed(),
            Rule::Invariant(rule) => (rule.holds)(after),
            Rule::Transition(rule) => (rule.holds)(before, after),
        }
    }
}

impl<A: Aggregate> Default for Prove<A>
where
    A::State: Symbolic,
    A::Commands: SymbolicCommands<A>,
{
    fn default() -> Self {
        let mut commands = Entries(Vec::new());
        A::Commands::each_symbolic(&mut commands);
        Prove {
            commands: commands.0,
            contexts: Vec::new(),
            limits: Limits::default(),
        }
    }
}

impl<A: Aggregate> Prove<A>
where
    A::State: Symbolic,
    A::Commands: SymbolicCommands<A>,
{
    /// A proof of every command `A` lists.
    pub fn new() -> Self {
        Self::default()
    }

    /// A request context `decide` may read with `cx.get::<T>()`: each proof
    /// takes it absent and any value.
    pub fn context<T: Symbolic + fmt::Debug + 'static>(mut self) -> Self {
        fn fresh<T: Symbolic + 'static>(name: &str, services: Services) -> Services {
            if choose(2) == 1 {
                services.with(T::fresh(name))
            } else {
                services
            }
        }
        fn shown<T: Symbolic + fmt::Debug + 'static>(
            name: &str,
            services: Services,
        ) -> (Services, ContextValue) {
            let mut shown = ContextValue {
                name: ContextType::of::<T>().name,
                value: None,
            };
            if choose(2) == 1 {
                let value = T::fresh(name);
                shown.value = Some(format!("{value:?}"));
                (services.with(value), shown)
            } else {
                (services, shown)
            }
        }
        self.contexts.push(Context {
            of: ContextType::of::<T>(),
            fresh: fresh::<T>,
            shown: shown::<T>,
        });
        self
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
        let plan = Plan {
            invariants: &invariants,
            contexts: &self.contexts,
            limits: self.limits,
        };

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
        rule: Rule<'_, A::State>,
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
        meaning::meanings::<A>(self.limits)
    }

    fn compare(&self, rule: &str, locked: &str) -> Comparison {
        meaning::compare::<A>(rule, locked, self.limits)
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
            Verdict::NotTranslated {
                at: unsupported.at,
                reason: unsupported.what,
            }
        } else if let Some(reason) = self
            .unknown
            .or(self.summary.incomplete)
            .or(self.summary.unknown)
        {
            Verdict::Unknown(reason)
        } else if let Some(reason) = self.unconfirmed {
            Verdict::Unconfirmed(reason)
        } else if self.summary.bounded {
            Verdict::Bounded(format!(
                "no list of up to {} items breaks it",
                limits.vec_bound
            ))
        } else {
            Verdict::Proved
        }
    }
}
