//! A story's steps as they run, over the state the steps share: one method
//! per kind of step, in a file per family of steps.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use crate::dynamic::{Name, ServiceKey, StreamRef, Val};
use crate::model::{ModelDef, NotInModel, Services};
use crate::runtime::{Inner, RunKey, Runtime, Scheduler};
use crate::story::{
    Config, Dialect, Fail, Provider, Reach, Replies, Step, StepFailed, failing, settle, shown,
    summarize, summarize_all,
};
use std::collections::{HashMap, HashSet};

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
        steps,
        scheduler,
        touched,
        step: 0,
        cursors: HashMap::new(),
        stream_cursors: HashMap::new(),
        committed_at: Vec::new(),
        replies: Replies::default(),
        provided: Services::default(),
        computed: Vec::new(),
        asserted_deaths: HashSet::new(),
    };
    for (index, step) in steps.iter().enumerate() {
        run.step(index, step).await?;
    }
    run.end()
}

/// What the steps of one run share.
struct StoryRun<'a, 's> {
    rt: &'a Runtime,
    config: &'a Config,
    steps: &'a [Step],
    scheduler: &'a mut (dyn Scheduler + 's),
    /// The streams the story touched, for the report's "events so far".
    touched: &'a mut Vec<StreamRef>,
    /// The step running, from 1.
    step: usize,
    /// How far the `then` steps read each instance's stream.
    cursors: HashMap<StreamRef, usize>,
    /// How far the `streamed` steps read each stream key.
    stream_cursors: HashMap<(Name, String), usize>,
    /// The step that committed each event, in the order of the runtime's commits.
    committed_at: Vec<usize>,
    /// What the last command or query answered, for the steps after it to assert.
    replies: Replies,
    provided: Services,
    /// What `provide_with` computes at each `when`, by the service's type.
    computed: Vec<(ServiceKey, Name, Provider)>,
    asserted_deaths: HashSet<RunKey>,
}

impl<'a> StoryRun<'a, '_> {
    async fn step(&mut self, index: usize, s: &'a Step) -> Result<(), StepFailed> {
        self.step = index + 1;
        {
            let commits = self.rt.state().commits.len();
            self.committed_at.resize(commits, index);
        }
        (self.replies).before_step(self.dialect(), matches!(s, Step::Rejected { .. }))?;
        let fail = failing(self.step, s.kind());
        match s {
            Step::Clock { at } => self.clock(index, at, fail).await,
            Step::Advance { by } => self.advance(by, fail).await,
            Step::Shred { subject } => self.shred(subject).await,
            Step::Provide { services, .. } => {
                self.provide(services);
                Ok(())
            }
            Step::ProvideWith { service, key, make } => {
                self.provide_with(service, key, make);
                Ok(())
            }
            Step::Carry { contexts, .. } => {
                self.carry(contexts);
                Ok(())
            }
            Step::Given { stream, commit, .. } => self.given(stream, &**commit, fail).await,
            Step::When { command, command_id, carried } => {
                self.when(command, command_id.as_deref(), carried.as_ref(), fail).await
            }
            Step::Then { stream, events } => self.then(stream, events, fail),
            Step::Rejected { rejection } => self.rejected(rejection, fail),
            Step::Replied { reply } => self.replied(reply, fail),
            Step::State { stream, check } => self.state(stream, check, fail),
            Step::View { view, key, check } => self.view(view, key, check.as_ref(), fail),
            Step::Emitted { view, key, check, .. } => self.emitted(view, key, &**check, fail),
            Step::Query(step) => self.query(step, fail),
            Step::Read(step) => self.read(step, fail),
            Step::Holds { name, check } => self.holds(name, check, fail).await,
            Step::Streamed { stream, key, check, .. } => {
                self.streamed(stream.clone(), key, &**check, fail)
            }
            Step::Revise { stream, run, quietly, .. } => {
                self.revise(stream, &**run, *quietly, fail).await
            }
            Step::Call { op, check } => self.call(op, check, fail),
            Step::Answer { op, answer } => self.answer(op, answer, fail).await,
            Step::Returned { op, expected } => self.returned(op, expected, fail),
            Step::Start { saga, key, input, carried } => {
                self.start(saga, key, input, carried.as_ref(), fail).await
            }
            Step::Signal { saga, key, signal, value } => {
                self.signal(saga, key, signal, value, fail).await
            }
            Step::Saga { saga, key, check, .. } => self.saga(saga, key, check, fail),
            Step::Resource { check, .. } => self.resource(&**check, fail),
        }
    }

    /// The model the story runs.
    fn model(&self) -> &'a ModelDef {
        &self.config.model.0
    }

    /// What `find` finds in the model, or the step fails saying why it is not there.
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

    /// Let everything the step set off run.
    async fn settle(&mut self) -> Result<(), StepFailed> {
        settle(self.rt, self.scheduler, self.step).await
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
        let at_end = |message: String| StepFailed {
            step: self.steps.len(),
            at_end: true,
            message,
            ..Default::default()
        };
        if let Some(death) =
            inner.deaths.iter().find(|death| !self.asserted_deaths.contains(&death.run))
        {
            return Err(at_end(format!(
                "saga {} run {} died with {}, which no step asserts",
                death.run.saga, death.run.key, death.defect
            )));
        }
        let inside = self.config.reach == Reach::WhiteBox;
        if inside && !inner.observed.is_empty() {
            return Err(at_end(format!(
                "real external system calls no step asserts (use returned, failed or died): {}",
                shown(dialect, &inner.observed)
            )));
        }
        if !inner.calls.is_empty() {
            return Err(at_end(format!(
                "unanswered external system calls at the end of the story: {}",
                shown(dialect, &inner.calls)
            )));
        }
        let loose = if inside { self.loose(&inner) } else { Vec::new() };
        if loose.is_empty() {
            return Ok(());
        }
        Err(StepFailed {
            detail: Some(loose.join("\n")),
            ..at_end(format!(
                "committed events no step asserts (assert them with then): {}",
                loose.join("; ")
            ))
        })
    }

    /// Every committed event past its stream's cursor: one no `then` asserts.
    fn loose(&mut self, inner: &Inner) -> Vec<String> {
        let dialect = self.dialect();
        self.committed_at.resize(inner.commits.len(), self.steps.len());
        let mut loose: Vec<String> = Vec::new();
        for (at, stream) in inner.streams.iter().enumerate() {
            let name = stream.source.clone();
            let from = self.cursors.get(&name).copied().unwrap_or(0);
            if stream.events.len() <= from {
                continue;
            }
            self.touch(name.clone());
            let rest = stream.events[from..].iter().map(|recorded| &recorded.event);
            let first = inner
                .commits
                .iter()
                .position(|commit| *commit == (at, stream.events[from].seq))
                .and_then(|c| self.committed_at.get(c));
            loose.push(format!(
                "{name}: {}{}",
                summarize_all(dialect, rest, "nothing new"),
                first.map_or(String::new(), |step| format!(" (from step {step})"))
            ));
        }
        loose
    }
}
