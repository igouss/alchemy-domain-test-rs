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
use crate::runtime::{Answer, InOrder, Scheduler, Shared, block_on, drive, new_runtime, undefined};
use crate::story::{Config, Outcome, START, SendFn, Story, sender};
use crate::time::Timestamp;
use crate::value::short_type_name;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::future::poll_fn;
use std::rc::Rc;

/// A command callers can send: one letter of the sequences `Verify` runs.
#[derive(Clone)]
pub struct Action {
    label: String,
    send: SendFn,
    undefined: Rc<dyn Fn(&Config) -> Option<String>>,
}

/// A command callers can send, for [`Verify::commands`].
pub fn act<C: Command>(command: C) -> Action {
    Action {
        label: format!("{command:?}"),
        send: sender(command),
        undefined: Rc::new(|config| undefined::<C>(&config.model.0)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    /// What no state of an aggregate may be.
    Invariant,
    /// What no command may do to an aggregate's state.
    Transition,
    /// True whenever nothing is left to react.
    ModelInvariant,
    /// True once every reaction and scheduled command has run.
    Eventually,
    /// What some sequence of commands must reach.
    Sometimes,
}

impl fmt::Display for RuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RuleKind::Invariant => "invariant",
            RuleKind::Transition => "transition",
            RuleKind::ModelInvariant => "model invariant",
            RuleKind::Eventually => "eventually",
            RuleKind::Sometimes => "sometimes",
        })
    }
}

/// How far a rule is known to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// No sequence run breaks it.
    Checked,
    /// A sequence breaks it.
    Broken,
    /// No sequence run looked at it: no command reached its aggregate.
    Unseen,
    /// A `sometimes`: a sequence reaches it.
    Reached,
    /// A `sometimes`: no sequence run reaches it.
    Unreached,
}

/// One rule of the model, and how far it is known to hold.
#[derive(Clone, Debug)]
pub struct Rule {
    /// `Account.NeverOverdrawn`, or `Bank.NoTransferLeftPending`.
    pub name: String,
    pub kind: RuleKind,
    pub standing: Standing,
    /// How many states, steps or sequences it was looked at in.
    pub seen: usize,
}

/// What a verification did.
#[derive(Clone, Debug)]
pub struct Report {
    pub rules: Vec<Rule>,
    /// How many sequences were run, short ones and walks.
    pub sequences: usize,
    /// The sequence that breaks a rule, as the steps of a story, when one does.
    pub story: Vec<String>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for rule in &self.rules {
            let (mark, standing) = match rule.standing {
                Standing::Checked => ("✓", "checked"),
                Standing::Reached => ("✓", "reached"),
                Standing::Broken => ("✗", "broken"),
                Standing::Unseen => ("?", "unseen"),
                Standing::Unreached => ("✗", "unreached"),
            };
            writeln!(
                f,
                "  {mark} {} ({}): {standing}, looked at {} times",
                rule.name, rule.kind, rule.seen
            )?;
        }
        write!(f, "  {} sequences run", self.sequences)
    }
}

/// A rule is broken, or part of the check was not done.
#[derive(Clone, Debug)]
pub struct NotVerified {
    pub message: String,
    pub report: Report,
}

impl fmt::Display for NotVerified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for NotVerified {}

struct Broken {
    rule: String,
    detail: String,
    trace: Vec<String>,
}

trait Picker {
    fn pick(&mut self, among: usize) -> usize;
}

/// Every pick in turn, depth first: each run replays the picks before the last one that has more to try.
#[derive(Default)]
struct Exhaustive {
    path: Vec<(usize, usize)>,
    depth: usize,
}

impl Picker for Exhaustive {
    fn pick(&mut self, among: usize) -> usize {
        if self.depth == self.path.len() {
            self.path.push((among, 0));
        }
        self.depth += 1;
        self.path[self.depth - 1].1.min(among - 1)
    }
}

impl Exhaustive {
    /// Move to the next run; `false` when every one was tried.
    fn advance(&mut self) -> bool {
        self.path.truncate(self.depth);
        self.depth = 0;
        while let Some((among, chosen)) = self.path.pop() {
            if chosen + 1 < among {
                self.path.push((among, chosen + 1));
                return true;
            }
        }
        false
    }
}

#[derive(Clone)]
struct Random(Rc<RefCell<u64>>);

impl Random {
    fn new(seed: u64) -> Random {
        Random(Rc::new(RefCell::new(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        )))
    }
    fn below(&self, among: usize) -> usize {
        let mut x = self.0.borrow_mut();
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % among.max(1)
    }
}
impl Picker for Random {
    fn pick(&mut self, among: usize) -> usize {
        self.below(among)
    }
}
impl Scheduler for Random {
    fn choose(&mut self, ready: &[String]) -> usize {
        self.below(ready.len())
    }
    fn ran(&mut self, _: &str, _: &[String]) {}
}

#[derive(Default)]
struct Tally {
    seen: HashMap<String, usize>,
    reached: HashMap<String, usize>,
    sequences: usize,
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
    answers: HashMap<(&'static str, &'static str), Vec<(String, Answer)>>,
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
        let list = self.answers.entry((O::SYSTEM, O::NAME)).or_default();
        for answer in answers {
            list.push(match answer {
                Ok(value) => (
                    format!(".succeed::<{name}>({value:?})"),
                    Answer::Success(Rc::new(value)),
                ),
                Err(error) => (
                    format!(".fail::<{name}>({error:?})"),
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
            if let Some(problem) = (action.undefined)(&self.config) {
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
                .map(|(rule, _)| (rule, RuleKind::Invariant))
                .chain(
                    aggregate
                        .transitions
                        .iter()
                        .map(|(rule, _)| (rule, RuleKind::Transition)),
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
        for (kind, list) in [
            (RuleKind::ModelInvariant, &model.invariants),
            (RuleKind::Eventually, &model.eventually),
        ] {
            for (rule, _) in list {
                let name = format!("{}.{rule}", model.name);
                let seen = tally.seen.get(&name).copied().unwrap_or(0);
                rules.push(Rule {
                    standing: standing(&name, seen),
                    name,
                    kind,
                    seen,
                });
            }
        }
        for (rule, _) in &model.sometimes {
            let name = format!("{}.{rule}", model.name);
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
        trace: &mut Vec<String>,
    ) -> Result<(), Broken> {
        for _ in 0..1000 {
            if let Err(detail) = poll_fn(|cx| drive(rt, scheduler, cx)).await {
                return Err(Broken {
                    rule: "the model settles".to_string(),
                    detail,
                    trace: trace.clone(),
                });
            }
            let mut inner = rt.borrow_mut();
            if inner.calls.is_empty() {
                return Ok(());
            }
            let call = inner.calls.remove(0);
            let Some(answers) = self
                .answers
                .get(&(call.system, call.op))
                .filter(|answers| !answers.is_empty())
            else {
                return Err(Broken {
                    rule: "every call is answered".to_string(),
                    detail: format!(
                        "{}.{} is stubbed and called, and Verify was given no answers for it: add .answers::<Op>([...])",
                        call.system, call.op
                    ),
                    trace: trace.clone(),
                });
            };
            let (label, answer) = &answers[picks.pick(answers.len())];
            trace.push(format!(
                ".call::<{}>(json!({}))",
                label.split(['<', '>']).nth(1).unwrap_or("Op"),
                call.args
            ));
            trace.push(label.clone());
            *call.slot.borrow_mut() = Some(answer.clone());
            inner.wake(call.task);
        }
        Err(Broken {
            rule: "the model settles".to_string(),
            detail: "it keeps calling external systems".to_string(),
            trace: trace.clone(),
        })
    }

    /// Hold the model, settled, against its rules.
    fn inspect(
        &self,
        rt: &Shared,
        trace: &[String],
        tally: &mut Tally,
        at_rest: bool,
    ) -> Result<(), Broken> {
        let inner = rt.borrow();
        let model = &self.config.model.0;
        let broken = |rule: String, detail: String| Broken {
            rule,
            detail,
            trace: trace.to_vec(),
        };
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
        let rules = if at_rest {
            &model.eventually
        } else {
            &model.invariants
        };
        for (rule, holds) in rules {
            let name = format!("{}.{rule}", model.name);
            *tally.seen.entry(name.clone()).or_default() += 1;
            if !holds(&world) {
                let detail = if at_rest {
                    "it does not hold once everything has run"
                } else {
                    "it does not hold with nothing left to react"
                };
                return Err(broken(name, detail.to_string()));
            }
        }
        for (rule, holds) in &model.sometimes {
            if holds(&world) {
                *tally
                    .reached
                    .entry(format!("{}.{rule}", model.name))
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
        let mut trace: Vec<String> = Vec::new();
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
        trace: &mut Vec<String>,
    ) -> Result<(), Broken> {
        for n in 0..length {
            let action = &self.actions[picks.pick(self.actions.len())];
            match (action.send)(rt, &format!("verify:{}", n + 1), &self.services) {
                Ok(Outcome::Accepted(_)) => trace.push(format!(".when({})", action.label)),
                Ok(Outcome::Rejected(rejection)) => trace.push(format!(
                    ".when({})  // rejected: {}",
                    action.label,
                    rejection.brief()
                )),
                Err(detail) => {
                    return Err(Broken {
                        rule: "every command is defined".to_string(),
                        detail,
                        trace: trace.clone(),
                    });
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
                trace.push(format!(".clock({:?})", Timestamp(inner.now).to_iso()));
            }
            let settled = self.quiesce(rt, picks, scheduler, trace).await;
            self.inspect(rt, trace, tally, false)?;
            settled?;
        }
        if rt.borrow().next_due().is_some() {
            return Err(Broken {
                rule: "the model comes to rest".to_string(),
                detail: "it still schedules work after 1000 moves of the clock".to_string(),
                trace: trace.clone(),
            });
        }
        self.inspect(rt, trace, tally, true)
    }
}

/// The report, or how the model is not verified: the rule a sequence breaks,
/// the rules no sequence looked at, and what of the check was left undone.
fn conclude(
    rules: Vec<Rule>,
    sequences: usize,
    broken: Option<&Broken>,
    undone: Vec<String>,
) -> Result<Report, NotVerified> {
    let mut message: Vec<String> = Vec::new();
    let mut story: Vec<String> = Vec::new();
    if let Some(found) = broken {
        let kind = rules
            .iter()
            .find(|rule| rule.name == found.rule)
            .map_or(String::new(), |rule| format!(" ({})", rule.kind));
        message.push(format!("{}{kind} is broken: {}", found.rule, found.detail));
        message.push("  The sequence that breaks it, as a story:".to_string());
        message.push("    story.scenario()".to_string());
        message.extend(found.trace.iter().map(|line| format!("        {line}")));
        story.clone_from(&found.trace);
    } else if undone.is_empty() {
        for rule in &rules {
            match rule.standing {
                Standing::Unreached => message.push(format!(
                    "{} (sometimes) is never reached: no sequence run gets there",
                    rule.name
                )),
                Standing::Unseen => message.push(format!(
                    "{} ({}) was never looked at: no command given reaches its aggregate",
                    rule.name, rule.kind
                )),
                _ => {}
            }
        }
    }
    message.extend(undone);
    let report = Report {
        rules,
        sequences,
        story,
    };
    if message.is_empty() {
        Ok(report)
    } else {
        message.push(String::new());
        message.push(report.to_string());
        Err(NotVerified {
            message: message.join("\n"),
            report,
        })
    }
}
