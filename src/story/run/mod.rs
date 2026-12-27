//! A story's steps as they run, over the state the steps share: one method per kind of step.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod rules;
mod sagas;

use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::model::{ModelDef, NotInModel};
use crate::runtime::{Inner, RunKey, Runtime, Scheduler};
use crate::story::{
    Carried, ClientStep, Config, Dialect, Fail, ModelStep, Reach, Replies, Step, StepFailed,
    StepKind, failing, hand_over, settle, shown, summarize, summarize_all,
};
use std::collections::{HashMap, HashSet};

use environment::{ClockPhase, ServiceEnv, WhenCarried};
pub(super) use rules::Held;

/// Run a story's steps, then check what none of them accounted for.
pub(super) async fn run_steps(
    rt: &Runtime,
    config: &Config,
    steps: &[Step],
    scheduler: &mut dyn Scheduler,
    touched: &mut Vec<StreamRef>,
) -> Result<(), StepFailed> {
    let mut run = StoryRun {
        rt,
        config,
        step_count: steps.len(),
        scheduler,
        touched,
        step: 0,
        clock_phase: ClockPhase::Initial,
        cursors: HashMap::new(),
        stream_cursors: HashMap::new(),
        committed_at: Vec::new(),
        replies: Replies::default(),
        services: ServiceEnv::default(),
        asserted_deaths: HashSet::new(),
        held: Held::of(steps),
    };
    for (index, step) in steps.iter().enumerate() {
        run.step(index, step).await?;
        run.hand_over()?;
        run.hold_rules();
    }
    run.end()
}

struct StoryRun<'a, 's> {
    rt: &'a Runtime,
    config: &'a Config,
    step_count: usize,
    scheduler: &'a mut (dyn Scheduler + 's),
    /// The streams the story touched, for the report's "events so far".
    touched: &'a mut Vec<StreamRef>,
    /// The step running, from 1.
    step: usize,
    /// Whether any non-`Provide` step has already run at the current time.
    clock_phase: ClockPhase,
    /// How far the `then` steps read each instance's stream.
    cursors: HashMap<StreamRef, usize>,
    /// How far the `streamed` steps read each stream key.
    stream_cursors: HashMap<(Name, String), usize>,
    /// The step that committed each event, in the order of the runtime's commits.
    committed_at: Vec<usize>,
    replies: Replies,
    services: ServiceEnv,
    asserted_deaths: HashSet<RunKey>,
    held: Held,
}

impl<'a> StoryRun<'a, '_> {
    async fn step(&mut self, index: usize, s: &'a Step) -> Result<(), StepFailed> {
        self.step = index + 1;
        {
            let commits = self.rt.state().commits.len();
            self.committed_at.resize(commits, index);
        }
        let is_rejected = matches!(s, Step::Client(ClientStep::Rejected { .. }));
        self.replies.before_step(self.dialect(), is_rejected)?;
        let kind = s.kind();
        let fail = failing(self.step, kind);
        match s {
            Step::Client(client) => self.client_step(client, fail).await?,
            Step::Model(model) => self.model_step(model, fail).await?,
        }
        if kind != StepKind::Provide {
            self.clock_phase = ClockPhase::Running;
        }
        Ok(())
    }

    async fn client_step(&mut self, s: &'a ClientStep, fail: impl Fail) -> Result<(), StepFailed> {
        match s {
            ClientStep::Clock { at } => self.clock(at, fail).await,
            ClientStep::Advance { by } => self.advance(by, fail).await,
            ClientStep::Carry { carry, .. } => {
                self.services.apply_static(carry);
                Ok(())
            }
            ClientStep::When { command, carried } => {
                self.when(command, None, carried.as_ref().map(WhenCarried::Static), fail).await
            }
            ClientStep::Rejected { rejection } => self.rejected(rejection, fail),
            ClientStep::Replied { reply } => self.replied(reply, fail),
            ClientStep::Query(step) => self.query(step, fail),
            ClientStep::Holds { name, check } => self.holds(name, check, fail).await,
        }
    }

    async fn model_step(&mut self, s: &'a ModelStep, fail: impl Fail) -> Result<(), StepFailed> {
        match s {
            ModelStep::Shred { subject, reuse } => self.shred(subject, *reuse).await,
            ModelStep::Carry { carry, .. } => {
                self.services.apply_computed(carry);
                Ok(())
            }
            ModelStep::Given { stream, events } => self.given(stream, events, fail).await,
            ModelStep::WhenAs { command, command_id, carried } => {
                let carried = carried.as_ref().map(|carried| match carried {
                    Carried::Value(services) => WhenCarried::Static(services),
                    Carried::Computed(make) => WhenCarried::Computed(make),
                });
                self.when(command, Some(command_id), carried, fail).await
            }
            ModelStep::WhenComputed { command, carried } => {
                self.when(command, None, Some(WhenCarried::Computed(carried)), fail).await
            }
            ModelStep::WhenQuiet { command, command_id, carried } => {
                let carried = carried.as_ref().map(|carried| match carried {
                    Carried::Value(services) => WhenCarried::Static(services),
                    Carried::Computed(make) => WhenCarried::Computed(make),
                });
                let quiet_streams = self.clean_streams();
                let before_len = self.rt.state().streams.len();
                self.when(command, command_id.as_deref(), carried, fail).await?;
                self.advance_quiet_cursors(quiet_streams, before_len);
                Ok(())
            }
            ModelStep::ClockQuiet { at } => {
                let quiet_streams = self.clean_streams();
                let before_len = self.rt.state().streams.len();
                self.clock(at, fail).await?;
                self.advance_quiet_cursors(quiet_streams, before_len);
                Ok(())
            }
            ModelStep::AdvanceQuiet { by } => {
                let quiet_streams = self.clean_streams();
                let before_len = self.rt.state().streams.len();
                self.advance(by, fail).await?;
                self.advance_quiet_cursors(quiet_streams, before_len);
                Ok(())
            }
            ModelStep::Then { stream, events } => self.then(stream, events, fail),
            ModelStep::State { stream, check } => self.state(stream, check, fail),
            ModelStep::View { view, key, expect } => self.view(view, key, expect, fail),
            ModelStep::Emitted { view, key, expect } => self.emitted(view, key, expect, fail),
            ModelStep::Read(step) => self.read(step, fail),
            ModelStep::HoldsRule { rule } => self.holds_rule(rule, fail),
            ModelStep::Streamed { stream, key, expected } => {
                self.streamed(stream, key, expected, fail)
            }
            ModelStep::Revise { stream, revision, quietly } => {
                self.revise(stream, revision, *quietly, fail).await
            }
            ModelStep::Call { op, check } => self.call(op, check, fail),
            ModelStep::Answer { op, answer } => self.answer(op, answer, fail).await,
            ModelStep::Returned { op, expected } => self.returned(op, expected, fail),
            ModelStep::Start { saga, key, input } => self.start(saga, key, input, fail).await,
            ModelStep::Signal { saga, key, signal, value } => {
                self.signal(saga, key, signal, value, fail).await
            }
            ModelStep::Saga { saga, key, check, .. } => self.saga(saga, key, check, fail),
            ModelStep::Resource { check, .. } => self.resource(&**check, fail),
        }
    }

    fn model(&self) -> &'a ModelDef {
        &self.config.model.0
    }

    fn known<T>(
        &self,
        find: impl FnOnce(&'a ModelDef) -> Result<T, NotInModel>,
        fail: impl Fail,
    ) -> Result<T, StepFailed> {
        find(self.model()).map_err(|why| fail(why.to_string()))
    }

    fn dialect(&self) -> &'a dyn Dialect {
        &*self.config.dialect
    }

    fn brief(&self, value: &Val) -> String {
        summarize(self.dialect(), value)
    }

    fn touch(&mut self, name: StreamRef) {
        if !self.touched.contains(&name) {
            self.touched.push(name);
        }
    }

    async fn settle(&mut self) -> Result<(), StepFailed> {
        settle(self.rt, self.scheduler, self.step).await
    }

    /// Hand every batch the run holds over as a step ends, as upstream's
    /// Story drains after each step: a batch holds only what one step gave a
    /// key (a command's events, a `given`'s, a rewrite's rows).
    fn hand_over(&self) -> Result<(), StepFailed> {
        hand_over(self.rt, self.step)
    }

    /// After the last step: what no step accounted for fails the story. A
    /// story of what a client sees accounts for no committed event and no
    /// real external call, which no client sees.
    fn end(mut self) -> Result<(), StepFailed> {
        if let Some(unasserted) = self.replies.unasserted(self.dialect()) {
            return Err(unasserted);
        }
        let dialect = self.dialect();
        let rt = self.rt;
        let inner = rt.state();
        if let Some(death) =
            inner.deaths.iter().find(|death| !self.asserted_deaths.contains(&death.run))
        {
            return Err(StepFailed::at_end(format!(
                "saga {} run {} died with {}, which no step asserts",
                death.run.saga, death.run.key, death.defect
            )));
        }
        let inside = self.config.reach == Reach::WhiteBox;
        if inside && !inner.observed.is_empty() {
            return Err(StepFailed::at_end(format!(
                "real external system calls no step asserts (use returned, failed or died): {}",
                shown(dialect, &inner.observed)
            )));
        }
        if !inner.calls.is_empty() {
            return Err(StepFailed::at_end(format!(
                "unanswered external system calls at the end of the story: {}",
                shown(dialect, &inner.calls)
            )));
        }
        let loose = if inside { self.loose(&inner) } else { Vec::new() };
        if loose.is_empty() {
            return Ok(());
        }
        Err(StepFailed::at_end(format!(
            "committed events no step asserts (assert them with then): {}",
            crate::story::step::joined(&loose, "; ")
        ))
        .with_detail(loose.join("\n")))
    }

    fn clean_streams(&self) -> Vec<StreamRef> {
        let inner = self.rt.state();
        inner
            .streams
            .iter()
            .filter(|stream| {
                self.cursors.get(&stream.source).copied().unwrap_or(0) == stream.events.len()
            })
            .map(|stream| stream.source.clone())
            .collect()
    }

    fn advance_quiet_cursors(&mut self, clean: Vec<StreamRef>, before_len: usize) {
        let inner = self.rt.state();
        for name in clean {
            if let Some(stream) = inner.stream(self.model(), &name) {
                self.cursors.insert(name, stream.events.len());
            }
        }
        for stream in inner.streams.iter().skip(before_len) {
            self.cursors.insert(stream.source.clone(), stream.events.len());
        }
    }

    /// Every committed event past its stream's cursor: one no `then` asserts.
    fn loose(&mut self, inner: &Inner) -> Vec<String> {
        let dialect = self.dialect();
        self.committed_at.resize(inner.commits.len(), self.step_count);
        let mut loose: Vec<String> = Vec::new();
        for (at, stream) in inner.streams.iter().enumerate() {
            let name = stream.source.clone();
            let from = self.cursors.get(&name).copied().unwrap_or(0);
            if stream.events.len() <= from {
                continue;
            }
            let has_quiet =
                !self.config.quiet.aggregates.is_empty() || !self.config.quiet.streams.is_empty();
            let (first, kept): (Option<usize>, Vec<&Val>) = if has_quiet {
                let spec = &self.model().aggregates[stream.aggregate];
                let stream_id = crate::story::StreamId {
                    stream: name.clone(),
                    key: crate::dynamic::Key::of_spec(&spec.name, spec.ty),
                };
                let mut first = None;
                let mut kept = Vec::new();
                for recorded in &stream.events[from..] {
                    let step = inner
                        .commits
                        .iter()
                        .position(|commit| *commit == (at, recorded.seq))
                        .and_then(|c| self.committed_at.get(c))
                        .copied()
                        .unwrap_or(self.step_count);
                    if !self.config.quiet.is_quiet(&stream_id, step) {
                        if first.is_none() {
                            first = Some(step);
                        }
                        kept.push(&recorded.event);
                    }
                }
                (first, kept)
            } else {
                let rest = stream.events[from..].iter().map(|recorded| &recorded.event).collect();
                let first = inner
                    .commits
                    .iter()
                    .position(|commit| *commit == (at, stream.events[from].seq))
                    .and_then(|c| self.committed_at.get(c))
                    .copied();
                (first, rest)
            };
            if kept.is_empty() {
                continue;
            }
            self.touch(name.clone());
            let summary = summarize_all(dialect, kept, "nothing new");
            loose.push(match first {
                Some(step) => format!("{name}: {summary} (from step {step})"),
                None => format!("{name}: {summary}"),
            });
        }
        loose
    }
}
