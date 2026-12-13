//! The obligations: per command, whether it is ever accepted, where it
//! dies, and whether the state it leaves is one its type allows; per rule
//! and command, whether the rule survives the command from any state the
//! invariants allow. They run the library's own `decide`, `evolve`
//! and rules.

mod command;
mod confirm;
mod request_contexts;

use super::{EachSymbolicCommand, SymbolicCommands, SymbolicContext};
use crate::Symbolic;
use crate::Timestamp;
use crate::aggregate::rules::StepInputs;
use crate::aggregate::{Step, Transition};
use crate::dynamic::Key;
use crate::prove::prover::explore::{self, Limits, Summary};
use crate::prove::prover::meaning;
use crate::prove::{
    CommandProof, Counterexample, Death, Fits, Proof, ProofKind, Row, RuleProof, Verdict,
};
use crate::verify::Action;
use crate::verify::proving::{Comparison, Meaning, Proven, Prover};
use crate::{Aggregate, Command, Cx, Handles, Invariant};
use std::any::{Any, TypeId};
use std::fmt;
use std::time::Instant;

use command::explore_command;
pub(crate) use command::{clock, decide_cx, sent};
pub(crate) use request_contexts::{Context, FreshContexts, ShownContexts, contexts};

/// The latest time the clock reads in a proof: 2100-01-01T00:00:00Z, as
/// upstream's prover has it.
const LATEST: Timestamp = Timestamp::from_millis(4_102_444_800_000);

const ASSUMPTIONS: [&str; 6] = [
    "the clock reads any time from 1970-01-01T00:00:00Z to 2100-01-01T00:00:00Z, one per command: decide's cx.now() and every event's envelope.at(); it is not ordered after the times the state holds",
    "a time in a command or context is any time Timestamp::parse reads, from year 0000 to 9999; a time in a state too, which each command is proved to keep (the state stays one its type allows)",
    "decide's cx.command_id() is any id, and its cx.version() any version from 0; each event's envelope is Aggregate/proof, its number on the stream from 1, and command id \"proof\", committed at the clock's time",
    "a request context a command declares is any value of its type, for decide and the transitions alike; one it does not declare is absent",
    "the commands are those the aggregate lists in type Commands, every one the model sends it",
    "a Sealed<T> is sealed, of any subject and any value: the runtime seals what a command carries before decide sees it",
];

/// Proves an aggregate's invariants and transitions against every command
/// it lists in `Aggregate::Commands`, with the library's own traits:
/// `Handles::decide`, `Aggregate::evolve`, `invariants()` and
/// `transitions()`.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prove::{CommandProof, ContextValue, Death, Fits, Limits, Proof};
/// # use alchemy_domain_test::prove::{ProofKind, Prove, Row, RuleProof};
/// # use bank_domain::Account;
/// let proof: Proof = Prove::new(Account).limits(Limits { max_paths: 5_000, ..Limits::default() }).run();
/// // No withdrawal overdraws an account, whatever its state and amount ...
/// assert!(proof.verdict("NeverOverdrawn", "WithdrawMoney").unwrap().is_proved());
/// // ... and, an amount never being negative, no deposit does: nor does any other command.
/// let overdrawn: &RuleProof = proof.rule("NeverOverdrawn").unwrap();
/// assert_eq!(overdrawn.kind, ProofKind::Invariant { initially: true });
/// for Row { command, verdict, .. } in &overdrawn.commands {
///     assert!(verdict.is_proved(), "{command}: {}", verdict.reason());
/// }
/// // Each proof starts from a state the types allow, and every command leaves one.
/// let fits: &Fits = proof.fits();
/// assert!(fits.initial && fits.kept());
/// // A deposit into a balance near the top of `Int` overflows: the proof shows on what inputs.
/// let deposit: &CommandProof = proof.command("DepositMoney").unwrap();
/// let Some(Death { counterexample, defect }) = &deposit.dies else { panic!("{proof}") };
/// assert_eq!(defect, "Int addition overflowed");
/// let [ContextValue { name, .. }] = &counterexample.context[..] else { panic!("{proof}") };
/// assert_eq!(name, "CurrentActor");
/// ```
///
/// The fix: a balance kept in a range, with an amount in one as `Cents` is, and
/// a deposit past the range refused. No deposit dies, and the rule is proved:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::prove::Prove;
/// #[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
/// struct Funds {
///     #[symbolic(range = 0..=1_000_000_000)]
///     balance: Int,
/// }
///
/// #[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
/// #[command(rejection = OverTheTop)]
/// struct Deposit {
///     #[symbolic(range = 0..=4_294_967_295)]
///     amount: Int,
/// }
/// # #[derive(Clone, Debug, PartialEq, Message)]
/// # struct OverTheTop;
/// # #[derive(Debug, Block)]
/// # struct Wallet;
/// # impl Aggregate for Wallet {
/// #     type State = Funds;
/// #     type Event = Int;
/// #     type Commands = Deposit;
/// #     fn evolve(funds: Funds, amount: &Int, _: &Envelope<'_>) -> Funds {
/// #         Funds { balance: funds.balance + *amount }
/// #     }
/// #     fn invariants() -> Vec<Invariant<Funds>> {
/// #         vec![Invariant::new("NeverOverdrawn", rule!(|funds| funds.balance >= 0))]
/// #     }
/// # }
///
/// impl Handles<Deposit> for Wallet {
///     # fn target(_: &Deposit) -> String { "w-1".to_string() }
///     fn decide(funds: &Funds, deposit: &Deposit, _: &Cx<'_>) -> Result<Vec<Int>, OverTheTop> {
///         if funds.balance + deposit.amount > 1_000_000_000 {
///             return Err(OverTheTop);
///         }
///         Ok(vec![deposit.amount])
///     }
///     # fn reply(_: &Funds, _: &Deposit) {}
/// }
///
/// let proof = Prove::new(Wallet).run();
/// assert!(proof.command("Deposit").unwrap().dies.is_none(), "{proof}");
/// assert!(proof.verdict("NeverOverdrawn", "Deposit").unwrap().is_proved());
/// assert!(proof.fits().kept());
/// ```
///
/// A rule the code breaks, and what a verification does with it:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::prove::{Counterexample, Prove, Verdict};
/// # use alchemy_domain_test::verify::Deaths;
/// #[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
/// struct Level { level: Int }
///
/// #[derive(Debug, Block)]
/// struct Dial;
///
/// impl Aggregate for Dial {
///     type State = Level;
///     type Event = Int;
///     type Commands = Turn;
///     fn evolve(_: Level, level: &Int, _: &Envelope<'_>) -> Level {
///         Level { level: *level }
///     }
///     fn invariants() -> Vec<Invariant<Level>> {
///         vec![Invariant::new("InRange", rule!(|dial| dial.level >= 0 && dial.level <= 1_000))]
///     }
/// }
///
/// /// Turns the dial, by any amount: a turn down past 0 is not refused.
/// #[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
/// #[command(rejection = TooFar)]
/// struct Turn { by: Int }
///
/// #[derive(Clone, Debug, PartialEq, Message)]
/// struct TooFar;
///
/// impl Handles<Turn> for Dial {
///     fn target(_: &Turn) -> String { "one".to_string() }
///     fn decide(dial: &Level, turn: &Turn, _: &Cx<'_>) -> Result<Vec<Int>, TooFar> {
///         if dial.level + turn.by > 1_000 {
///             return Err(TooFar);
///         }
///         Ok(vec![dial.level + turn.by])
///     }
///     fn reply(_: &Level, _: &Turn) {}
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let proof = Prove::new(Dial).run();
///     let Some(Verdict::Violated(broken)) = proof.verdict("InRange", "Turn") else { panic!("{proof}") };
///     let Counterexample { command, after, .. } = broken.as_ref();
///     println!("{command} leaves {after}");
///
///     // A verification sends the command the prover found, which breaks the rule in its search;
///     // and the death of a turn that overflows the sum fails it once `Deaths::Fail` says so.
///     let not = Verify::new(&InMemory::new(Model::builder("Dials").aggregate(Dial).build()?))
///         .commands([act(Turn { by: 5 })])
///         .prove(Prove::new(Dial))
///         .deaths(Deaths::Fail)
///         .run()
///         .expect_err("the death fails it");
///     assert!(not.message().contains(&format!(".when({command})")), "{not}");
///     assert!(not.message().contains("Dial.Turn dies from a state the rules allow"), "{not}");
///     Ok(())
/// }
/// ```
#[must_use = "nothing is proved until it is run"]
pub struct Prove<A: Aggregate> {
    commands: Vec<Entry<A>>,
    limits: Limits,
}

impl<A: Aggregate> fmt::Debug for Prove<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prove")
            .field("commands", &self.commands.iter().map(|entry| entry.name).collect::<Vec<_>>())
            .field("limits", &self.limits)
            .finish()
    }
}

/// A command the aggregate lists. `fresh`, `contexts` and `decide` are for
/// a rule a lock reads.
pub(crate) struct Entry<A: Aggregate> {
    name: &'static str,
    pub(crate) id: TypeId,
    explore: fn(&Plan<'_, A>, Rule<'_, A>) -> Explored,
    pub(crate) fresh: fn(&str) -> Box<dyn Shown>,
    pub(crate) contexts: Vec<Context>,
    pub(crate) decide: Decide<A>,
}

/// What `decide` records for a command an entry's `fresh` made, from a
/// state: none when it rejects it.
pub(crate) type Decide<A> =
    fn(&<A as Aggregate>::State, &dyn Any, &Cx<'_>) -> Option<Vec<<A as Aggregate>::Event>>;

/// A value as a proof makes it and a report shows it.
pub(crate) trait Shown: Any + fmt::Debug {}

impl<T: Any + fmt::Debug> Shown for T {}

fn fresh<T: Symbolic + fmt::Debug + 'static>(name: &str) -> Box<dyn Shown> {
    Box::new(T::fresh(name))
}

/// An entry's `Decide`, for a `C`: none sent without a request context `C` declares.
fn decided<A: Handles<C>, C: Command>(
    state: &A::State,
    command: &dyn Any,
    cx: &Cx<'_>,
) -> Option<Vec<A::Event>> {
    A::decide(state, command.downcast_ref()?, &cx.declaring().ok()?).ok()
}

struct Entries<A: Aggregate>(Vec<Entry<A>>);

impl<A: Aggregate> EachSymbolicCommand<A> for Entries<A>
where
    A::State: Symbolic,
{
    fn command<C: Command + Symbolic>(&mut self)
    where
        A: Handles<C>,
        C::Context: SymbolicContext,
    {
        self.0.push(Entry {
            name: C::NAME,
            id: TypeId::of::<C>(),
            explore: explore_command::<A, C>,
            fresh: fresh::<C>,
            contexts: contexts::<C::Context>(),
            decide: decided::<A, C>,
        });
    }
}

struct Plan<'a, A: Aggregate> {
    invariants: &'a [Invariant<A::State>],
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
        Prove { commands: commands.0, limits: Limits::default() }
    }

    fn reading(&self) -> meaning::Reading<'_, A> {
        meaning::Reading { commands: &self.commands, limits: self.limits }
    }

    /// Explore within `limits`, instead of `Limits::default()`.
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

    fn proven(&self) -> Proven {
        let started = Instant::now();
        let invariants = A::invariants();
        let transitions = A::transitions();
        let plan = Plan { invariants: &invariants, limits: self.limits };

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
                kind: ProofKind::Invariant { initially: initial[i] },
                commands: self.rows(&plan, Rule::Invariant(rule), &mut counterexamples),
            });
        }
        for rule in &transitions {
            rules.push(RuleProof {
                name: rule.name,
                kind: ProofKind::Transition,
                commands: self.rows(&plan, Rule::Transition(rule), &mut counterexamples),
            });
        }
        Proven {
            proof: Proof {
                aggregate: A::NAME,
                ty: TypeId::of::<A>(),
                commands,
                fits,
                rules,
                assumptions: ASSUMPTIONS.iter().map(ToString::to_string).collect(),
                elapsed: started.elapsed(),
            },
            counterexamples,
        }
    }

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
    fn aggregate(&self) -> Key {
        Key::of::<A>()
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
