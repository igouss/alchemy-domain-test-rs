//! One sequence of commands, run on fresh sessions of the system and its
//! reference: what it breaks, each with the story that does it again.

use crate::Timestamp;
use crate::driver::Driver;
use crate::dynamic::Val;
use crate::model::Services;
use crate::story::{InSession, ScriptStep};
use crate::{Defect, Exit};
use std::fmt;
use std::ops::ControlFlow;

use super::super::Answered;
use super::super::contexts::{Pick, carry};
use super::super::search::{Done, Finding, FindingOf, Picker, Runs};
use super::counterexample::{Did, Side, asked, provided, said, same, sent, story_of, unasserted};
use super::runs::{DriverRuns, Shown};
use super::{Claim, Probed};

/// What a sequence is doing, kept while a driver runs it: what a panic in
/// the driver's code reports. It is said only when it panics.
#[derive(Clone, Copy)]
pub(super) enum Doing {
    Starting(Side),
    Clock(Side, Timestamp),
    /// Sending a side the act at this index.
    Sending(Side, usize),
    /// Checking the system against the invariant at this index.
    Checking(usize),
    /// Asking a side the probe at this index.
    Probing(Side, usize),
}

/// A session of a side that did not start: what ends the search.
pub(super) struct NoSession {
    side: Side,
    defect: Defect,
}

impl fmt::Display for NoSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = match self.side {
            Side::System => "system",
            Side::Reference => "reference",
        };
        write!(f, "the {side} could not start a session: {}", self.defect)
    }
}

struct Sessions<'r, S, R: Driver> {
    system: S,
    /// The reference and its session, while it is compared with: until they diverge.
    reference: Option<(&'r R, R::Session)>,
    /// The latest time the sequence set the clock to.
    clock: Option<Timestamp>,
    /// The values the story provided last, as one value: what a typed story
    /// carries; and the services they make, which everything is sent with.
    carried: Vec<Pick>,
    services: Services,
}

impl<D: Driver, R: Driver> Runs for DriverRuns<'_, D, R> {
    /// A property, by its place.
    type Property = usize;
    type Shown = Shown;
    type Looked = usize;
    type Did = Did;
    type Doing = Doing;
    type Stop = NoSession;
    const SHRINKS: bool = true;

    /// A driver orders its own work: a sequence picks only its acts.
    fn reorders(&self) -> bool {
        false
    }

    /// Run the acts picked, in order, each picked before the first runs.
    async fn run(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), NoSession> {
        let among = self.acts.len();
        let picks: Vec<usize> = (0..length).map(|_| picks.pick(among)).collect();
        self.steps(&picks, done).await
    }

    async fn run_trace(&self, _: &mut dyn Picker, done: &mut Done<Self>) -> Result<(), NoSession> {
        let picks: Vec<usize> = (0..self.actions.len())
            .filter_map(|action| self.acts.iter().position(|act| act.action == action))
            .collect();
        self.steps(&picks, done).await
    }

    /// A panic in a driver's code ends the sequence: a death of the side it
    /// panicked on.
    fn died(&self, done: &mut Done<Self>, why: String) -> Result<(), NoSession> {
        let (side, what, ending) = self.panicked(done.doing.take());
        let (property, whose) = match side {
            Side::System => (self.never_dies(), ""),
            Side::Reference => (self.reference_never_dies(), "the reference: "),
        };
        let detail = format!("{whose}{what} panicked: {why}");
        Self::found(done, property, side, detail, ending);
        Ok(())
    }
}

impl<'s, D: Driver, R: Driver> DriverRuns<'s, D, R> {
    pub(super) async fn steps(
        &self,
        picks: &[usize],
        done: &mut Done<Self>,
    ) -> Result<(), NoSession> {
        if !self.provided.is_empty() {
            done.trace.push(Did::Provided(self.contexts.step(&self.provided)));
        }
        done.doing = Some(Doing::Starting(Side::System));
        let system = (self.system.start().await)
            .map_err(|defect| NoSession { side: Side::System, defect })?;
        let reference = match self.reference {
            Some(reference) => {
                done.doing = Some(Doing::Starting(Side::Reference));
                match reference.start().await {
                    Ok(session) => Some((reference, session)),
                    Err(defect) => {
                        self.system.stop(system).await;
                        return Err(NoSession { side: Side::Reference, defect });
                    }
                }
            }
            None => None,
        };
        done.doing = None;
        let mut sessions = Sessions {
            system,
            reference,
            clock: None,
            carried: self.provided.clone(),
            services: self.contexts.services(&self.provided),
        };
        if self.checked(&mut sessions, done).await.is_continue() {
            for &pick in picks {
                if let Some(at) = self.actions[self.acts[pick].action].at
                    && sessions.clock.is_none_or(|clock| at > clock)
                {
                    sessions.clock = Some(at);
                    if self.clocked(&mut sessions, at, done).await.is_break()
                        || self.checked(&mut sessions, done).await.is_break()
                    {
                        break;
                    }
                }
                if self.sent(&mut sessions, pick, done).await.is_break()
                    || self.checked(&mut sessions, done).await.is_break()
                {
                    break;
                }
            }
        }
        self.system.stop(sessions.system).await;
        if let Some((reference, session)) = sessions.reference {
            reference.stop(session).await;
        }
        Ok(())
    }

    async fn clocked(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        at: Timestamp,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let step = || vec![ScriptStep::Clock(at)];
        done.doing = Some(Doing::Clock(Side::System, at));
        done.look(self.never_dies());
        if let Err(defect) = self.system.set_clock(&mut sessions.system, at).await {
            let detail = format!("the clock could not be set to {at}: {defect}");
            Self::found(done, self.never_dies(), Side::System, detail, step());
            return ControlFlow::Break(());
        }
        if let Some((reference, session)) = sessions.reference.as_mut() {
            done.doing = Some(Doing::Clock(Side::Reference, at));
            done.look(self.reference_never_dies());
            if let Err(defect) = reference.set_clock(session, at).await {
                let detail = format!("the reference's clock could not be set to {at}: {defect}");
                let property = self.reference_never_dies();
                Self::found(done, property, Side::Reference, detail, step());
                return ControlFlow::Break(());
            }
        }
        done.doing = None;
        done.trace.push(Did::Clock(at));
        ControlFlow::Continue(())
    }

    async fn sent(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        pick: usize,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let act = &self.acts[pick];
        if carry(&mut sessions.carried, &act.picks) {
            provided(&mut done.trace, self.contexts.step(&act.picks));
            sessions.services = self.contexts.services(&sessions.carried);
        }
        let action = &self.actions[act.action];
        let command = &action.sending.key;
        let value = &action.sending.command;
        let what = || value.code().to_string();
        let when = || when_step(value);
        done.doing = Some(Doing::Sending(Side::System, pick));
        let services = &sessions.services;
        let system = (self.system).send(&mut sessions.system, command, value, services).await;
        done.look(self.never_dies());
        let reference = match sessions.reference.as_mut() {
            Some((reference, session)) => {
                done.doing = Some(Doing::Sending(Side::Reference, pick));
                done.look(self.reference_never_dies());
                Some(reference.send(session, command, value, services).await)
            }
            None => None,
        };
        done.doing = None;
        let mut go = ControlFlow::Continue(());
        if let Exit::Die(defect) = &system {
            let detail = format!("{} died: {defect}", what());
            Self::found(done, self.never_dies(), Side::System, detail, when());
            go = ControlFlow::Break(());
        }
        if let Some(Exit::Die(defect)) = &reference {
            let detail = format!("the reference died on {}: {defect}", what());
            let property = self.reference_never_dies();
            Self::found(done, property, Side::Reference, detail, when());
            go = ControlFlow::Break(());
        }
        if let (ControlFlow::Continue(()), Some(answer)) = (go, &reference) {
            done.look(self.conforms());
            if !same(&system, answer) {
                let asked = what();
                let detail = format!("they answer {asked} differently");
                let answered = Answered {
                    asked,
                    system: said(&system, "replied"),
                    reference: said(answer, "replied"),
                };
                let ending = sent(value, answer);
                let property = self.conforms();
                Self::found(done, property, Side::Reference, detail, ending).shown.answered =
                    Some(answered);
                sessions.reference = None;
            }
        }
        done.trace.push(Did::Sent { command: value.clone(), system, reference });
        go
    }

    async fn checked(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        for (index, claim) in self.invariants.iter().enumerate() {
            if (done.findings.iter()).any(|finding| finding.property == index) {
                continue;
            }
            let holds = || holds_step(claim);
            done.doing = Some(Doing::Checking(index));
            done.look(self.never_dies());
            let mut session = InSession {
                driver: self.system,
                session: &mut sessions.system,
                services: &sessions.services,
            };
            let checked = claim.check.run(&mut session).await;
            done.doing = None;
            if checked.is_ok() {
                done.look(index);
            }
            match checked {
                Ok(Ok(())) => {}
                Ok(Err(why)) => {
                    Self::found(done, index, Side::System, why.to_string(), holds());
                }
                Err(defect) => {
                    let detail = format!("{} asked a query that died: {defect}", claim.name);
                    let property = self.never_dies();
                    Self::found(done, property, Side::System, detail, holds());
                    return ControlFlow::Break(());
                }
            }
        }
        self.probed(sessions, done).await
    }

    async fn probed(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let Some((reference, session)) = sessions.reference.as_mut() else {
            return ControlFlow::Continue(());
        };
        for (index, probe) in self.probes.iter().enumerate() {
            let what = || probe_said(probe);
            let page = probe.page.clone().unwrap_or_default();
            let services = &sessions.services;
            done.doing = Some(Doing::Probing(Side::System, index));
            let system = (self.system)
                .query(&mut sessions.system, &probe.query, &probe.input, &page, services)
                .await;
            done.look(self.never_dies());
            done.doing = Some(Doing::Probing(Side::Reference, index));
            let answer =
                (reference).query(session, &probe.query, &probe.input, &page, services).await;
            done.look(self.reference_never_dies());
            done.doing = None;
            let mut go = ControlFlow::Continue(());
            if let Exit::Die(defect) = &system {
                let detail = format!("{} died: {defect}", what());
                let ending = asked(probe, &answer);
                Self::found(done, self.never_dies(), Side::System, detail, ending);
                go = ControlFlow::Break(());
            }
            if let Exit::Die(defect) = &answer {
                let detail = format!("the reference died on {}: {defect}", what());
                let ending = asked(probe, &system);
                let property = self.reference_never_dies();
                Self::found(done, property, Side::Reference, detail, ending);
                go = ControlFlow::Break(());
            }
            if go.is_break() {
                return go;
            }
            done.look(self.conforms());
            if !same(&system, &answer) {
                let question = what();
                let detail = format!("they answer {question} differently");
                let answered = Answered {
                    asked: question,
                    system: said(&system, "answered"),
                    reference: said(&answer, "answered"),
                };
                let ending = asked(probe, &answer);
                let property = self.conforms();
                Self::found(done, property, Side::Reference, detail, ending).shown.answered =
                    Some(answered);
                sessions.reference = None;
                break;
            }
        }
        ControlFlow::Continue(())
    }

    /// What a panic while `doing` reports: on which side, said how, and
    /// the steps that do it again.
    fn panicked(&self, doing: Option<Doing>) -> (Side, String, Vec<ScriptStep>) {
        match doing {
            None => (Side::System, "the sequence".to_string(), Vec::new()),
            Some(Doing::Starting(side)) => (side, "starting a session".to_string(), Vec::new()),
            Some(Doing::Clock(side, at)) => {
                (side, format!("setting the clock to {at}"), vec![ScriptStep::Clock(at)])
            }
            Some(Doing::Sending(side, pick)) => {
                let action = &self.actions[self.acts[pick].action];
                let value = &action.sending.command;
                let step = when_step(value);
                (side, value.code().to_string(), step)
            }
            Some(Doing::Checking(index)) => {
                let claim = &self.invariants[index];
                (Side::System, format!("checking {}", claim.name), holds_step(claim))
            }
            Some(Doing::Probing(side, index)) => {
                let probe = &self.probes[index];
                (side, probe_said(probe), unasserted(probe))
            }
        }
    }

    fn found(
        done: &mut Done<Self>,
        property: usize,
        side: Side,
        detail: String,
        ending: Vec<ScriptStep>,
    ) -> &mut FindingOf<Self> {
        let sends = ending.iter().any(|step| step.command().is_some());
        let done_sends = (done.trace.iter()).filter(|did| matches!(did, Did::Sent { .. })).count();
        let commands = done_sends + usize::from(sends);
        let story = story_of(&done.trace, side, ending);
        done.findings.push(Finding {
            property,
            length: commands,
            detail,
            shown: Shown { steps: story, answered: None },
            out_of_order: false,
        });
        let last = done.findings.len() - 1;
        &mut done.findings[last]
    }
}

fn when_step(value: &Val) -> Vec<ScriptStep> {
    vec![ScriptStep::When(value.code().to_string())]
}

fn holds_step(claim: &Claim) -> Vec<ScriptStep> {
    vec![ScriptStep::Holds { name: claim.name.to_string(), probing: claim.check.probing() }]
}

fn probe_said(probe: &Probed) -> String {
    format!("{}({})", probe.query.name(), probe.input.code())
}
