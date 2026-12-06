//! One sequence of commands, run on fresh sessions of the system and its
//! reference: what it breaks, each with the spec that does it again.

use crate::driver::{CommandRef, Driver};
use crate::dynamic::ClockAt;
use crate::message::Exit;
use crate::spec::probe::{InSession, held};
use crate::spec::step::SpecStep;
use crate::time::Timestamp;
use std::ops::ControlFlow;

use super::super::Action;
use super::super::run::{message, unwinding};
use super::counterexample::{Did, Side, asked, said, same, sent, spec_of, unasserted};
use super::report::Answered;
use super::search::{Finding, Search};

/// What a sequence did so far, kept outside its run: a panic in a
/// driver's code leaves it to report.
pub(super) struct Done {
    trace: Vec<Did>,
    /// How many commands it sent.
    commands: usize,
    /// What it is doing, while it does it: on which side, said how, and
    /// the steps that do it again.
    doing: Option<(Side, String, Vec<SpecStep>)>,
    findings: Vec<Finding>,
    /// Each invariant this sequence broke: it is not checked again.
    broken: Vec<bool>,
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
                let why = message(&*payload);
                let (side, what, ending) = done.doing.take().unwrap_or((
                    Side::System,
                    "the sequence".to_string(),
                    Vec::new(),
                ));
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
        done.doing = Some((Side::System, "starting a session".into(), Vec::new()));
        let system = (self.system.start().await)
            .map_err(|defect| format!("the system could not start a session: {defect}"))?;
        let reference = match self.reference {
            Some(reference) => {
                done.doing = Some((Side::Reference, "starting a session".into(), Vec::new()));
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
            let action = &self.settings.actions[pick];
            if let Some(at) = action.at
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
                .sent(&mut sessions, action, looked, done)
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
        let step = || {
            vec![SpecStep::Clock {
                at: ClockAt::At(at),
            }]
        };
        let what = format!("setting the clock to {at}");
        done.doing = Some((Side::System, what.clone(), step()));
        looked[self.never_dies()] += 1;
        if let Err(defect) = self.system.set_clock(&mut sessions.system, at).await {
            let detail = format!("the clock could not be set to {at}: {defect}");
            self.found(done, self.never_dies(), Side::System, detail, step());
            return ControlFlow::Break(());
        }
        if let (true, Some(reference), Some(session)) =
            (sessions.live, self.reference, sessions.reference.as_mut())
        {
            done.doing = Some((Side::Reference, what, step()));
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

    /// Send a command to both sides, and compare their answers.
    async fn sent(
        &self,
        sessions: &mut Sessions<D::Session, R::Session>,
        action: &Action,
        looked: &mut [usize],
        done: &mut Done,
    ) -> ControlFlow<()> {
        let command = CommandRef {
            key: action.sending.key.clone(),
            name: action.sending.name.clone(),
        };
        let value = &action.sending.command;
        let what = format!("{value:?}");
        let when = || {
            vec![SpecStep::When {
                command: command.clone(),
                value: value.clone(),
            }]
        };
        done.doing = Some((Side::System, what.clone(), when()));
        let services = &self.services;
        let system = (self.system)
            .send(&mut sessions.system, &command, value, services)
            .await;
        looked[self.never_dies()] += 1;
        let reference = match (sessions.live, self.reference, sessions.reference.as_mut()) {
            (true, Some(reference), Some(session)) => {
                done.doing = Some((Side::Reference, what.clone(), when()));
                looked[self.reference_never_dies()] += 1;
                Some(reference.send(session, &command, value, services).await)
            }
            _ => None,
        };
        done.doing = None;
        let commands = done.commands + 1;
        let mut go = ControlFlow::Continue(());
        if let Exit::Die(defect) = &system {
            let detail = format!("{what} died: {defect}");
            self.found(done, self.never_dies(), Side::System, detail, when());
            go = ControlFlow::Break(());
        }
        if let Some(Exit::Die(defect)) = &reference {
            let detail = format!("the reference died on {what}: {defect}");
            let property = self.reference_never_dies();
            self.found(done, property, Side::Reference, detail, when());
            go = ControlFlow::Break(());
        }
        if let (ControlFlow::Continue(()), Some(answer)) = (go, &reference) {
            looked[self.conforms()] += 1;
            if !same(&system, answer) {
                let answered = Answered {
                    asked: what.clone(),
                    system: said(&system, "replied"),
                    reference: said(answer, "replied"),
                };
                let detail = format!("they answer {what} differently");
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
            let holds = || {
                vec![SpecStep::Holds {
                    name: claim.name.clone(),
                    check: claim.check.clone(),
                }]
            };
            done.doing = Some((Side::System, format!("checking {}", claim.name), holds()));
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
        for probe in self.probes {
            let what = format!("{}({:?})", probe.query.name(), probe.input);
            let page = probe.page.clone().unwrap_or_default();
            let services = &self.services;
            done.doing = Some((Side::System, what.clone(), unasserted(probe)));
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
            done.doing = Some((Side::Reference, what.clone(), unasserted(probe)));
            let answer = (reference)
                .query(session, &probe.query, &probe.input, &page, services)
                .await;
            looked[self.reference_never_dies()] += 1;
            done.doing = None;
            let mut go = ControlFlow::Continue(());
            if let Exit::Die(defect) = &system {
                let detail = format!("{what} died: {defect}");
                let ending = asked(probe, &answer);
                self.found(done, self.never_dies(), Side::System, detail, ending);
                go = ControlFlow::Break(());
            }
            if let Exit::Die(defect) = &answer {
                let detail = format!("the reference died on {what}: {defect}");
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
                let answered = Answered {
                    asked: what.clone(),
                    system: said(&system, "answered"),
                    reference: said(&answer, "answered"),
                };
                let detail = format!("they answer {what} differently");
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
