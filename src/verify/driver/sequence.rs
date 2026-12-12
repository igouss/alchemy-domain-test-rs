//! One sequence of commands, run on fresh sessions of the system and its
//! reference: what it breaks, each with the story that does it again.

use crate::driver::Driver;
use crate::dynamic::{Key, Val};
use crate::message::Exit;
use crate::model::Services;
use crate::story::{InSession, Sending, Step, held};
use crate::time::Timestamp;
use std::ops::ControlFlow;

use super::super::contexts::{Pick, carry, provide};
use super::super::search::{Done, Finding, FindingOf, Picker, Runs};
use super::counterexample::{Did, Side, asked, said, same, sent, story_of, unasserted};
use super::report::Answered;
use super::runs::{DriverRuns, Shown};
use super::{Claim, Probed};

/// What a sequence is doing, kept while a driver runs it: what a panic in
/// the driver's code reports. It is said only when it panics.
#[derive(Clone, Copy)]
pub(super) enum Doing {
    /// Starting a session on a side.
    Starting(Side),
    /// Setting a side's clock.
    Clock(Side, Timestamp),
    /// Sending a side the act at this index.
    Sending(Side, usize),
    /// Checking the system against the invariant at this index.
    Checking(usize),
    /// Asking a side the probe at this index.
    Probing(Side, usize),
}

/// The sessions a sequence runs in.
struct Sessions<S, T> {
    system: S,
    reference: Option<T>,
    /// Whether the reference is still compared with: until they diverge.
    live: bool,
    /// The latest time the sequence set the clock to.
    clock: Option<Timestamp>,
    /// The values provided, and the services they make.
    provided: Vec<Pick>,
    services: Services,
    /// The values the story provided last, as one value: what a typed story carries.
    carried: Vec<Pick>,
}

impl<D: Driver, R: Driver> Runs for DriverRuns<'_, D, R> {
    /// A property, by its place.
    type Property = usize;
    type Shown = Shown;
    type Looked = usize;
    type Did = Did;
    type Doing = Doing;
    /// A session that did not start, said.
    type Stop = String;
    const SHRINKS: bool = true;

    /// Run the acts picked, in order, each picked before the first runs.
    async fn run(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), String> {
        let among = self.acts.len();
        let picks: Vec<usize> = (0..length).map(|_| picks.pick(among)).collect();
        self.steps(&picks, done).await
    }

    /// A panic in a driver's code ends the sequence: a death of the side it
    /// panicked on.
    fn died(&self, done: &mut Done<Self>, why: String) -> Result<(), String> {
        let (side, what, ending) = self.panicked(done.doing.take());
        let (property, whose) = match side {
            Side::System => (self.never_dies(), ""),
            Side::Reference => (self.reference_never_dies(), "the reference: "),
        };
        let detail = format!("{whose}{what} panicked: {why}");
        self.found(done, property, side, detail, ending);
        Ok(())
    }
}

impl<D: Driver, R: Driver> DriverRuns<'_, D, R> {
    /// Start fresh sessions, then send the acts `picks` names, in order.
    async fn steps(&self, picks: &[usize], done: &mut Done<Self>) -> Result<(), String> {
        done.doing = Some(Doing::Starting(Side::System));
        let system = (self.system.start().await)
            .map_err(|defect| format!("the system could not start a session: {defect}"))?;
        let reference = match self.reference {
            Some(reference) => {
                done.doing = Some(Doing::Starting(Side::Reference));
                Some((reference.start().await).map_err(|defect| {
                    format!("the reference could not start a session: {defect}")
                })?)
            }
            None => None,
        };
        done.doing = None;
        let mut sessions = Sessions {
            live: reference.is_some(),
            system,
            reference,
            clock: None,
            provided: self.provided.clone(),
            services: self.contexts.services(&self.provided),
            carried: self.provided.last().copied().into_iter().collect(),
        };
        if self.checked(&mut sessions, done).await.is_break() {
            return Ok(());
        }
        for &pick in picks {
            if let Some(at) = self.actions[self.acts[pick].action].at
                && sessions.clock.is_none_or(|clock| at > clock)
            {
                sessions.clock = Some(at);
                if self.clocked(&mut sessions, at, done).await.is_break()
                    || self.checked(&mut sessions, done).await.is_break()
                {
                    return Ok(());
                }
            }
            if self.sent(&mut sessions, pick, done).await.is_break()
                || self.checked(&mut sessions, done).await.is_break()
            {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Move the clock of both sides to `at`.
    async fn clocked(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        at: Timestamp,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let step = || vec![Step::Clock { at: at.into() }];
        done.doing = Some(Doing::Clock(Side::System, at));
        done.look(self.never_dies());
        if let Err(defect) = self.system.set_clock(&mut sessions.system, at).await {
            let detail = format!("the clock could not be set to {at}: {defect}");
            self.found(done, self.never_dies(), Side::System, detail, step());
            return ControlFlow::Break(());
        }
        if let (true, Some(reference), Some(session)) =
            (sessions.live, self.reference, sessions.reference.as_mut())
        {
            done.doing = Some(Doing::Clock(Side::Reference, at));
            done.look(self.reference_never_dies());
            if let Err(defect) = reference.set_clock(session, at).await {
                let detail = format!("the reference's clock could not be set to {at}: {defect}");
                let property = self.reference_never_dies();
                self.found(done, property, Side::Reference, detail, step());
                return ControlFlow::Break(());
            }
        }
        done.doing = None;
        done.trace.push(Did::Clock(at));
        ControlFlow::Continue(())
    }

    /// Send both sides the command of the act at `pick`, with what it
    /// provides, and compare their answers.
    async fn sent(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        pick: usize,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let act = &self.acts[pick];
        if carry(&mut sessions.carried, &act.picks) {
            done.trace.push(Did::Provided(self.contexts.step(&act.picks)));
            provide(&mut sessions.provided, &act.picks);
            sessions.services = self.contexts.services(&sessions.provided);
        }
        let action = &self.actions[act.action];
        let command = &action.sending.key;
        let value = &action.sending.command;
        let what = || format!("{value:?}");
        let when = || when_step(command, value);
        done.doing = Some(Doing::Sending(Side::System, pick));
        let services = &sessions.services;
        let system = (self.system).send(&mut sessions.system, command, value, services).await;
        done.look(self.never_dies());
        let reference = match (sessions.live, self.reference, sessions.reference.as_mut()) {
            (true, Some(reference), Some(session)) => {
                done.doing = Some(Doing::Sending(Side::Reference, pick));
                done.look(self.reference_never_dies());
                Some(reference.send(session, command, value, services).await)
            }
            _ => None,
        };
        done.doing = None;
        let mut go = ControlFlow::Continue(());
        if let Exit::Die(defect) = &system {
            let detail = format!("{} died: {defect}", what());
            self.found(done, self.never_dies(), Side::System, detail, when());
            go = ControlFlow::Break(());
        }
        if let Some(Exit::Die(defect)) = &reference {
            let detail = format!("the reference died on {}: {defect}", what());
            let property = self.reference_never_dies();
            self.found(done, property, Side::Reference, detail, when());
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
                let ending = sent(command, value, answer);
                let property = self.conforms();
                self.found(done, property, Side::Reference, detail, ending).shown.answered =
                    Some(answered);
                sessions.live = false;
            }
        }
        done.trace.push(Did::Sent {
            command: command.clone(),
            value: value.clone(),
            system,
            reference,
        });
        go
    }

    /// Check every invariant not yet broken on the system, then ask both
    /// sides every probe query, while they are compared.
    async fn checked(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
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
            let checked = held(&claim.check, &mut session).await;
            done.doing = None;
            if checked.is_ok() {
                done.look(index);
            }
            match checked {
                Ok(Ok(())) => {}
                Ok(Err(why)) => {
                    self.found(done, index, Side::System, why.to_string(), holds());
                }
                Err(defect) => {
                    let detail = format!("{} asked a query that died: {defect}", claim.name);
                    let property = self.never_dies();
                    self.found(done, property, Side::System, detail, holds());
                    return ControlFlow::Break(());
                }
            }
        }
        self.probed(sessions, done).await
    }

    /// Ask both sides every probe query, while they are compared.
    async fn probed(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let (true, Some(reference), Some(session)) =
            (sessions.live, self.reference, sessions.reference.as_mut())
        else {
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
                self.found(done, self.never_dies(), Side::System, detail, ending);
                go = ControlFlow::Break(());
            }
            if let Exit::Die(defect) = &answer {
                let detail = format!("the reference died on {}: {defect}", what());
                let ending = asked(probe, &system);
                let property = self.reference_never_dies();
                self.found(done, property, Side::Reference, detail, ending);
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
                self.found(done, property, Side::Reference, detail, ending).shown.answered =
                    Some(answered);
                sessions.live = false;
                break;
            }
        }
        ControlFlow::Continue(())
    }

    /// What a panic while `doing` reports: on which side, said how, and
    /// the steps that do it again.
    fn panicked(&self, doing: Option<Doing>) -> (Side, String, Vec<Step>) {
        match doing {
            None => (Side::System, "the sequence".to_string(), Vec::new()),
            Some(Doing::Starting(side)) => (side, "starting a session".to_string(), Vec::new()),
            Some(Doing::Clock(side, at)) => {
                (side, format!("setting the clock to {at}"), vec![Step::Clock { at: at.into() }])
            }
            Some(Doing::Sending(side, pick)) => {
                let action = &self.actions[self.acts[pick].action];
                let value = &action.sending.command;
                let step = when_step(&action.sending.key, value);
                (side, format!("{value:?}"), step)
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

    /// Keep what this sequence broke: the story that provides what was
    /// provided first, does what it did so far, asserting `side`'s answers,
    /// and ends with `ending`.
    /// It counts the commands the story sends: those done, and the one
    /// `ending` sends, if it does.
    fn found<'d>(
        &self,
        done: &'d mut Done<Self>,
        property: usize,
        side: Side,
        detail: String,
        ending: Vec<Step>,
    ) -> &'d mut FindingOf<Self> {
        let sends = ending.iter().any(|step| matches!(step, Step::When { .. }));
        let done_sends = (done.trace.iter()).filter(|did| matches!(did, Did::Sent { .. })).count();
        let commands = done_sends + usize::from(sends);
        let story = story_of(self.start(), &done.trace, side, ending);
        done.findings.push(Finding {
            property,
            length: commands,
            detail,
            shown: Shown { story, answered: None },
        });
        let last = done.findings.len() - 1;
        &mut done.findings[last]
    }
}

/// The step that sends `value` as `command`.
fn when_step(command: &Key, value: &Val) -> Vec<Step> {
    vec![Step::When {
        command: Sending { key: command.clone(), command: value.clone() },
        command_id: None,
        carried: None,
    }]
}

/// The step that checks an invariant.
fn holds_step(claim: &Claim) -> Vec<Step> {
    vec![Step::Holds { name: claim.name.clone(), check: claim.check.clone() }]
}

/// A probe, as a report says it.
fn probe_said(probe: &Probed) -> String {
    format!("{}({:?})", probe.query.name(), probe.input)
}
