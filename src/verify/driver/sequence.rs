//! One sequence of commands, run on fresh sessions of the system and its
//! reference: what it breaks, each with the spec that does it again.

use crate::driver::{CommandRef, Driver};
use crate::dynamic::{ClockAt, Val};
use crate::message::Exit;
use crate::spec::probe::{InSession, held};
use crate::spec::step::SpecStep;
use crate::time::Timestamp;
use std::ops::ControlFlow;

use super::super::Action;
use super::super::prover::panic_message;
use super::super::run::unwinding;
use super::counterexample::{Did, Side, asked, said, same, sent, spec_of, unasserted};
use super::report::Answered;
use super::search::{Finding, Search};
use super::{Claim, Probed};

/// What a sequence did so far, kept outside its run: a panic in a
/// driver's code leaves it to report.
pub(super) struct Done {
    trace: Vec<Did>,
    /// How many commands it sent.
    commands: usize,
    /// What it is doing, while it does it.
    doing: Option<Doing>,
    findings: Vec<Finding>,
    /// Each invariant this sequence broke: it is not checked again.
    broken: Vec<bool>,
}

/// What a sequence is doing, kept while a driver runs it: what a panic in
/// the driver's code reports. It is said only when it panics.
#[derive(Clone, Copy)]
enum Doing {
    /// Starting a session on a side.
    Starting(Side),
    /// Setting a side's clock.
    Clock(Side, Timestamp),
    /// Sending a side the action at this index.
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
}

impl<D: Driver, R: Driver> Search<'_, D, R> {
    /// Run the commands `picks` names, in order: what they break, or why
    /// they could not run (a session that did not start). A panic in a
    /// driver's code ends the sequence: a death of the side it panicked on.
    pub(super) async fn sequence(
        &self,
        picks: &[usize],
        looked: &mut [usize],
    ) -> Result<Vec<Finding>, String> {
        let mut done = Done {
            trace: Vec::new(),
            commands: 0,
            doing: None,
            findings: Vec::new(),
            broken: vec![false; self.settings.invariants.len()],
        };
        let ran = unwinding(self.steps(picks, looked, &mut done)).await;
        match ran {
            Ok(ran) => ran.map(|()| done.findings),
            Err(payload) => {
                let why = panic_message(&*payload);
                let (side, what, ending) = self.panicked(done.doing.take());
                let (property, whose) = match side {
                    Side::System => (self.never_dies(), ""),
                    Side::Reference => (self.reference_never_dies(), "the reference: "),
                };
                let detail = format!("{whose}{what} panicked: {why}");
                self.found(&mut done, property, side, detail, ending);
                Ok(done.findings)
            }
        }
    }

    async fn steps(
        &self,
        picks: &[usize],
        looked: &mut [usize],
        done: &mut Done,
    ) -> Result<(), String> {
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
        };
        if self.checked(&mut sessions, looked, done).await.is_break() {
            return Ok(());
        }
        for &pick in picks {
            if let Some(at) = self.settings.actions[pick].at
                && sessions.clock.is_none_or(|clock| at > clock)
            {
                sessions.clock = Some(at);
                if self
                    .clocked(&mut sessions, at, looked, done)
                    .await
                    .is_break()
                    || self.checked(&mut sessions, looked, done).await.is_break()
                {
                    return Ok(());
                }
            }
            if self
                .sent(&mut sessions, pick, looked, done)
                .await
                .is_break()
                || self.checked(&mut sessions, looked, done).await.is_break()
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
        looked: &mut [usize],
        done: &mut Done,
    ) -> ControlFlow<()> {
        let step = || clock_step(at);
        done.doing = Some(Doing::Clock(Side::System, at));
        looked[self.never_dies()] += 1;
        if let Err(defect) = self.system.set_clock(&mut sessions.system, at).await {
            let detail = format!("the clock could not be set to {at}: {defect}");
            self.found(done, self.never_dies(), Side::System, detail, step());
            return ControlFlow::Break(());
        }
        if let (true, Some(reference), Some(session)) =
            (sessions.live, self.reference, sessions.reference.as_mut())
        {
            done.doing = Some(Doing::Clock(Side::Reference, at));
            looked[self.reference_never_dies()] += 1;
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

    /// Send both sides the command of the action at `pick`, and compare
    /// their answers.
    async fn sent(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        pick: usize,
        looked: &mut [usize],
        done: &mut Done,
    ) -> ControlFlow<()> {
        let action = &self.settings.actions[pick];
        let command = command_of(action);
        let value = &action.sending.command;
        let what = || format!("{value:?}");
        let when = || when_step(&command, value);
        done.doing = Some(Doing::Sending(Side::System, pick));
        let services = &self.services;
        let system = (self.system)
            .send(&mut sessions.system, &command, value, services)
            .await;
        looked[self.never_dies()] += 1;
        let reference = match (sessions.live, self.reference, sessions.reference.as_mut()) {
            (true, Some(reference), Some(session)) => {
                done.doing = Some(Doing::Sending(Side::Reference, pick));
                looked[self.reference_never_dies()] += 1;
                Some(reference.send(session, &command, value, services).await)
            }
            _ => None,
        };
        done.doing = None;
        let commands = done.commands + 1;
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
            looked[self.conforms()] += 1;
            if !same(&system, answer) {
                let asked = what();
                let detail = format!("they answer {asked} differently");
                let answered = Answered {
                    asked,
                    system: said(&system, "replied"),
                    reference: said(answer, "replied"),
                };
                let ending = sent(&command, value, answer);
                let property = self.conforms();
                self.found(done, property, Side::Reference, detail, ending)
                    .answered = Some(answered);
                sessions.live = false;
            }
        }
        done.trace.push(Did::Sent {
            command,
            value: value.clone(),
            system,
            reference,
        });
        done.commands = commands;
        go
    }

    /// Check every invariant not yet broken on the system, then ask both
    /// sides every probe query, while they are compared.
    async fn checked(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        looked: &mut [usize],
        done: &mut Done,
    ) -> ControlFlow<()> {
        for (index, claim) in self.settings.invariants.iter().enumerate() {
            if done.broken[index] {
                continue;
            }
            let holds = || holds_step(claim);
            done.doing = Some(Doing::Checking(index));
            looked[self.never_dies()] += 1;
            let session = InSession {
                driver: self.system,
                session: &mut sessions.system,
                services: &self.services,
            };
            let checked = held(&claim.check, session).await;
            done.doing = None;
            if checked.is_ok() {
                looked[index] += 1;
            }
            match checked {
                Ok(Ok(())) => {}
                Ok(Err(why)) => {
                    done.broken[index] = true;
                    self.found(done, index, Side::System, why, holds());
                }
                Err(defect) => {
                    let detail = format!("{} asked a query that died: {defect}", claim.name);
                    let property = self.never_dies();
                    self.found(done, property, Side::System, detail, holds());
                    return ControlFlow::Break(());
                }
            }
        }
        self.probed(sessions, looked, done).await
    }

    /// Ask both sides every probe query, while they are compared.
    async fn probed(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        looked: &mut [usize],
        done: &mut Done,
    ) -> ControlFlow<()> {
        let (true, Some(reference), Some(session)) =
            (sessions.live, self.reference, sessions.reference.as_mut())
        else {
            return ControlFlow::Continue(());
        };
        for (index, probe) in self.probes.iter().enumerate() {
            let what = || probe_said(probe);
            let page = probe.page.clone().unwrap_or_default();
            let services = &self.services;
            done.doing = Some(Doing::Probing(Side::System, index));
            let system = (self.system)
                .query(
                    &mut sessions.system,
                    &probe.query,
                    &probe.input,
                    &page,
                    services,
                )
                .await;
            looked[self.never_dies()] += 1;
            done.doing = Some(Doing::Probing(Side::Reference, index));
            let answer = (reference)
                .query(session, &probe.query, &probe.input, &page, services)
                .await;
            looked[self.reference_never_dies()] += 1;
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
            looked[self.conforms()] += 1;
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
                self.found(done, property, Side::Reference, detail, ending)
                    .answered = Some(answered);
                sessions.live = false;
                break;
            }
        }
        ControlFlow::Continue(())
    }

    /// What a panic while `doing` reports: on which side, said how, and
    /// the steps that do it again.
    fn panicked(&self, doing: Option<Doing>) -> (Side, String, Vec<SpecStep>) {
        match doing {
            None => (Side::System, "the sequence".to_string(), Vec::new()),
            Some(Doing::Starting(side)) => (side, "starting a session".to_string(), Vec::new()),
            Some(Doing::Clock(side, at)) => {
                (side, format!("setting the clock to {at}"), clock_step(at))
            }
            Some(Doing::Sending(side, pick)) => {
                let action = &self.settings.actions[pick];
                let value = &action.sending.command;
                let step = when_step(&command_of(action), value);
                (side, format!("{value:?}"), step)
            }
            Some(Doing::Checking(index)) => {
                let claim = &self.settings.invariants[index];
                (
                    Side::System,
                    format!("checking {}", claim.name),
                    holds_step(claim),
                )
            }
            Some(Doing::Probing(side, index)) => {
                let probe = &self.probes[index];
                (side, probe_said(probe), unasserted(probe))
            }
        }
    }

    /// Keep what this sequence broke: the spec that provides what was
    /// provided, does what it did so far, asserting `side`'s answers, and
    /// ends with `ending`.
    /// It counts the commands the spec sends: those done, and the one
    /// `ending` sends, if it does.
    fn found<'d>(
        &self,
        done: &'d mut Done,
        property: usize,
        side: Side,
        detail: String,
        ending: Vec<SpecStep>,
    ) -> &'d mut Finding {
        let sends = ending
            .iter()
            .any(|step| matches!(step, SpecStep::When { .. }));
        let commands = done.commands + usize::from(sends);
        let spec = spec_of(&self.settings.provided, &done.trace, side, ending);
        done.findings.push(Finding {
            property,
            commands,
            detail,
            answered: None,
            spec,
        });
        let last = done.findings.len() - 1;
        &mut done.findings[last]
    }
}

/// The step that sets the clock to `at`.
fn clock_step(at: Timestamp) -> Vec<SpecStep> {
    vec![SpecStep::Clock {
        at: ClockAt::At(at),
    }]
}

/// The command an action sends.
fn command_of(action: &Action) -> CommandRef {
    CommandRef {
        key: action.sending.key.clone(),
        name: action.sending.name.clone(),
    }
}

/// The step that sends `value` as `command`.
fn when_step(command: &CommandRef, value: &Val) -> Vec<SpecStep> {
    vec![SpecStep::When {
        command: command.clone(),
        value: value.clone(),
    }]
}

/// The step that checks an invariant.
fn holds_step(claim: &Claim) -> Vec<SpecStep> {
    vec![SpecStep::Holds {
        name: claim.name.clone(),
        check: claim.check.clone(),
    }]
}

/// A probe, as a report says it.
fn probe_said(probe: &Probed) -> String {
    format!("{}({:?})", probe.query.name(), probe.input)
}
