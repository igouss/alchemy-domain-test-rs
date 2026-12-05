//! Verifies a model's rules: runs every sequence of a few commands, with
//! every answer an external system may give, then longer random walks, and
//! looks for one that breaks a rule.
//!
//! A story checks one example. A rule says what is always true: an
//! aggregate's `invariants` and `transitions`, and a model's `invariant`,
//! `eventually` and `sometimes`. A failure prints the shortest sequence found
//! that breaks the rule, as the steps of a story.
//!
//! Unlike the TypeScript original, nothing is proved symbolically: a rule
//! that passes is `Checked` in the sequences run, never `Proved`.

use crate::domain::{Command, Operation, Services};
use crate::runtime::{Answer, InOrder, Scheduler, Shared, block_on, drive, new_runtime};
use crate::story::{AnyCommand, Config, Outcome, START, Story};
use crate::value::short_type_name;
use std::any::TypeId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::poll_fn;
use std::rc::Rc;

mod report;
mod search;

pub use report::*;
use search::{Broken, Did, Exhaustive, Picker, Random, Tally};

/// A command callers can send: one letter of the sequences `Verify` runs.
#[derive(Clone)]
pub struct Action(Rc<dyn AnyCommand>);

/// A command callers can send, for [`Verify::commands`].
pub fn act<C: Command>(command: C) -> Action {
    Action(Rc::new(command))
}

/// Verifies the rules of a story's model.
///
/// ```ignore
/// Verify::new(&story)
///     .commands([
///         act(DepositMoney { account_id: "a-1".into(), amount: 50 }),
///         act(WithdrawMoney { account_id: "a-1".into(), amount: 80 }),
///     ])
///     .answers::<Score>([Ok(Scored { risk: 10 }), Ok(Scored { risk: 95 })])
///     .check();
/// ```
#[must_use = "nothing is verified until it is run: end it with .check()"]
pub struct Verify {
    config: Rc<Config>,
    actions: Vec<Action>,
    answers: HashMap<TypeId, Vec<(Rc<str>, Answer)>>,
    services: Services,
    depth: usize,
    budget: usize,
    walks: usize,
    walk_length: usize,
    seed: u64,
}

impl Verify {
    /// Verify the model a story runs, with the story's stubs and adapters.
    pub fn new(story: &Story) -> Verify {
        Verify {
            config: story.config.clone(),
            actions: Vec::new(),
            answers: HashMap::new(),
            services: Services::default(),
            depth: 2,
            budget: 100_000,
            walks: 200,
            walk_length: 12,
            seed: 1,
        }
    }

    /// The commands callers can send: a sequence is made of these.
    pub fn commands(mut self, actions: impl IntoIterator<Item = Action>) -> Self {
        self.actions.extend(actions);
        self
    }

    /// Every answer a stubbed operation may give: each call to it is tried with each.
    pub fn answers<O: Operation>(
        mut self,
        answers: impl IntoIterator<Item = Result<O::Output, O::Error>>,
    ) -> Self {
        let name = short_type_name::<O>();
        let list = self.answers.entry(TypeId::of::<O>()).or_default();
        for answer in answers {
            list.push(match answer {
                Ok(value) => (
                    format!(".succeed::<{name}>({value:?})").into(),
                    Answer::Success(Rc::new(value)),
                ),
                Err(error) => (
                    format!(".fail::<{name}>({error:?})").into(),
                    Answer::Failure(Rc::new(error)),
                ),
            });
        }
        self
    }

    /// A service every command is sent with, as a story's `provide`.
    pub fn provide<T: 'static>(mut self, service: T) -> Self {
        self.services = self.services.with(service);
        self
    }

    /// The most commands in a sequence that is run with every other. Default 2.
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// The most sequences to run before stopping. Default 100000.
    pub fn budget(mut self, budget: usize) -> Self {
        self.budget = budget;
        self
    }

    /// Longer sequences to run after every short one, each a walk of commands,
    /// answers and orders picked at random. Default: 200 of 12 commands. `walks(0, _)` runs none.
    pub fn walks(mut self, count: usize, length: usize) -> Self {
        self.walks = count;
        self.walk_length = length;
        self
    }

    /// The seed of the walks: the same seed picks the same walks.
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Verify on this thread: the report, or how the model is not verified.
    ///
    /// # Errors
    /// The rule a sequence breaks, or what of the check was not done.
    pub fn run(self) -> Result<Report, NotVerified> {
        block_on(self.run_async())
    }

    /// Verify on this thread, and panic with the report if the model is not verified.
    ///
    /// # Panics
    /// When the model is not verified.
    #[track_caller]
    pub fn check(self) {
        if let Err(not) = self.run() {
            panic!("\n{not}\n");
        }
    }

    /// Verify, awaiting whatever the story's adapters await.
    ///
    /// # Errors
    /// The rule a sequence breaks, or what of the check was not done.
    pub async fn run_async(self) -> Result<Report, NotVerified> {
        let mut tally = Tally::default();
        let mut broken: Option<Broken> = None;
        let mut undone: Vec<String> = Vec::new();
        if self.actions.is_empty() {
            undone.push("no commands were given: name the commands callers can send with .commands([act(...)])".to_string());
        }
        for action in &self.actions {
            if let Some(problem) = action.0.undefined(&self.config.model.0) {
                undone.push(problem);
            }
        }
        if undone.is_empty() {
            'short: for length in 1..=self.depth {
                let mut picks = Exhaustive::default();
                loop {
                    if tally.sequences >= self.budget {
                        undone.push(format!("the budget of {} sequences ran out before every sequence of {} commands was run", self.budget, self.depth));
                        break 'short;
                    }
                    if let Err(found) = self
                        .sequence(length, &mut picks, &RefCell::new(InOrder), &mut tally)
                        .await
                    {
                        broken = Some(found);
                        break 'short;
                    }
                    if !picks.advance() {
                        break;
                    }
                }
            }
            if broken.is_none() && undone.is_empty() {
                for walk in 0..self.walks {
                    let random = Random::new(self.seed.wrapping_add(walk as u64));
                    if let Err(found) = self
                        .sequence(
                            self.walk_length,
                            &mut random.clone(),
                            &RefCell::new(random),
                            &mut tally,
                        )
                        .await
                    {
                        broken = Some(found);
                        break;
                    }
                }
            }
        }

        let rules = self.rules(&tally, broken.as_ref());
        conclude(rules, tally.sequences, broken.as_ref(), undone)
    }

    /// Every rule of the model, and how far the sequences run show it to hold.
    fn rules(&self, tally: &Tally, broken: Option<&Broken>) -> Vec<Rule> {
        let model = &self.config.model.0;
        let mut rules: Vec<Rule> = Vec::new();
        let standing = |name: &str, seen: usize| match broken {
            Some(found) if found.rule == name => Standing::Broken,
            _ if seen == 0 => Standing::Unseen,
            _ => Standing::Checked,
        };
        for aggregate in &model.aggregates {
            let kinds = aggregate
                .invariants
                .iter()
                .map(|rule| (rule, RuleKind::Invariant))
                .chain(
                    aggregate
                        .transitions
                        .iter()
                        .map(|rule| (rule, RuleKind::Transition)),
                );
            for (rule, kind) in kinds {
                let name = format!("{}.{rule}", aggregate.name);
                let seen = tally.seen.get(&name).copied().unwrap_or(0);
                rules.push(Rule {
                    standing: standing(&name, seen),
                    name,
                    kind,
                    seen,
                });
            }
        }
        for kind in [RuleKind::ModelInvariant, RuleKind::Eventually] {
            for rule in model.rules(kind) {
                let name = format!("{}.{}", model.name, rule.name);
                let seen = tally.seen.get(&name).copied().unwrap_or(0);
                rules.push(Rule {
                    standing: standing(&name, seen),
                    name,
                    kind,
                    seen,
                });
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            let name = format!("{}.{}", model.name, rule.name);
            let seen = tally.reached.get(&name).copied().unwrap_or(0);
            rules.push(Rule {
                standing: if seen > 0 {
                    Standing::Reached
                } else {
                    Standing::Unreached
                },
                name,
                kind: RuleKind::Sometimes,
                seen,
            });
        }
        rules
    }

    /// Run the model until it waits for nothing but the clock: settle it, and
    /// answer each call it makes to a stubbed operation.
    async fn quiesce(
        &self,
        rt: &Shared,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        trace: &mut Vec<Did>,
    ) -> Result<(), Broken> {
        for _ in 0..1000 {
            if let Err(detail) = poll_fn(|cx| drive(rt, scheduler, cx)).await {
                return Err(Broken::new("the model settles", detail, trace));
            }
            let mut inner = rt.borrow_mut();
            if inner.calls.is_empty() {
                return Ok(());
            }
            let call = inner.calls.remove(0);
            let Some(answers) = self
                .answers
                .get(&call.operation)
                .filter(|answers| !answers.is_empty())
            else {
                return Err(Broken::new(
                    "every call is answered",
                    format!(
                        "{}.{} is stubbed and called, and Verify was given no answers for it: add .answers::<Op>([...])",
                        call.system, call.op
                    ),
                    trace,
                ));
            };
            let (label, answer) = &answers[picks.pick(answers.len())];
            trace.push(Did::Answered(call.name, call.args.clone(), label.clone()));
            *call.how.slot.borrow_mut() = Some(answer.clone());
            inner.wake(call.how.task);
        }
        Err(Broken::new(
            "the model settles",
            "it keeps calling external systems",
            trace,
        ))
    }

    /// Hold the model, settled, against its rules.
    fn inspect(
        &self,
        rt: &Shared,
        trace: &[Did],
        tally: &mut Tally,
        at_rest: bool,
    ) -> Result<(), Broken> {
        let inner = rt.borrow();
        let model = &self.config.model.0;
        let broken = |rule: String, detail: String| Broken::new(rule, detail, trace);
        if let Some(violation) = inner.violations.first() {
            return Err(broken(violation.rule.clone(), violation.detail.clone()));
        }
        if let Some(death) = inner.deaths.first() {
            return Err(broken(
                "no saga dies".to_string(),
                format!(
                    "saga {} run {} died with {}",
                    death.saga, death.key, death.defect
                ),
            ));
        }
        let world = inner.world();
        let kind = if at_rest {
            RuleKind::Eventually
        } else {
            RuleKind::ModelInvariant
        };
        for rule in model.rules(kind) {
            let name = format!("{}.{}", model.name, rule.name);
            *tally.seen.entry(name.clone()).or_default() += 1;
            if !(rule.holds)(&world) {
                let detail = if at_rest {
                    "it does not hold once everything has run"
                } else {
                    "it does not hold with nothing left to react"
                };
                return Err(broken(name, detail.to_string()));
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            if (rule.holds)(&world) {
                *tally
                    .reached
                    .entry(format!("{}.{}", model.name, rule.name))
                    .or_default() += 1;
            }
        }
        Ok(())
    }

    async fn sequence(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
    ) -> Result<(), Broken> {
        tally.sequences += 1;
        let rt = new_runtime(
            self.config.model.0.clone(),
            Rc::new(self.config.wiring.clone()),
            START,
        );
        let mut trace: Vec<Did> = Vec::new();
        let result = self
            .steps(&rt, length, picks, scheduler, tally, &mut trace)
            .await;
        for (rule, seen) in &rt.borrow().seen {
            *tally.seen.entry(rule.clone()).or_default() += seen;
        }
        result
    }

    async fn steps(
        &self,
        rt: &Shared,
        length: usize,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
        trace: &mut Vec<Did>,
    ) -> Result<(), Broken> {
        for n in 0..length {
            let Action(command) = &self.actions[picks.pick(self.actions.len())];
            match command.send(rt, &format!("verify:{}", n + 1), &self.services) {
                Ok(Outcome::Accepted(_)) => trace.push(Did::Sent(command.clone(), None)),
                Ok(Outcome::Rejected(rejection)) => {
                    trace.push(Did::Sent(command.clone(), Some(rejection)));
                }
                Err(detail) => {
                    return Err(Broken::new("every command is defined", detail, trace));
                }
            }
            let settled = self.quiesce(rt, picks, scheduler, trace).await;
            // A rule a commit broke is the finding, whatever else went wrong after it.
            self.inspect(rt, trace, tally, false)?;
            settled?;
        }
        // Let every scheduled command and every wait run out.
        for _ in 0..1000 {
            let Some(due) = rt.borrow().next_due() else {
                break;
            };
            {
                let mut inner = rt.borrow_mut();
                inner.now = inner.now.max(due);
                trace.push(Did::Clock(inner.now));
            }
            let settled = self.quiesce(rt, picks, scheduler, trace).await;
            self.inspect(rt, trace, tally, false)?;
            settled?;
        }
        if rt.borrow().next_due().is_some() {
            return Err(Broken::new(
                "the model comes to rest",
                "it still schedules work after 1000 moves of the clock",
                trace,
            ));
        }
        self.inspect(rt, trace, tally, true)
    }
}
