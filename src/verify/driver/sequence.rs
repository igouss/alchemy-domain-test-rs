//! One sequence of commands, run on fresh sessions of the system and its
//! reference: what it breaks, each with the story that does it again.

use crate::driver::Driver;
use crate::dynamic::Val;
use crate::story::{InSession, ProbeFailure, ScriptStep};
use crate::{Exit, Timestamp};
use std::ops::ControlFlow;

use super::super::Answered;
use super::super::search::{Done, Finding, Picker, Runs};
use super::counterexample::{Did, Side, asked, said, same, sent, story_of, unasserted};
use super::runs::{DriverProperty, DriverRuns, Shown};
use super::sessions::{CarriedContext, Doing, NoSession, ReferenceSession, Sessions};
use super::{Claim, Probed};

impl<D: Driver, R: Driver> Runs for DriverRuns<'_, D, R> {
    type Property = DriverProperty;
    type Shown = Shown;
    type Looked = DriverProperty;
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
        &mut self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), NoSession> {
        let among = self.acts.len();
        let picks: Vec<usize> = (0..length).map(|_| picks.pick(among)).collect();
        self.steps(&picks, done).await
    }

    async fn run_trace(
        &mut self,
        _: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), NoSession> {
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
            Side::System => (DriverProperty::SystemNeverDies, ""),
            Side::Reference => (DriverProperty::ReferenceNeverDies, "the reference: "),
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
        let system = {
            let _guard = done.enter(Doing::Starting(Side::System));
            self.system.start().await
        }
        .map_err(|defect| NoSession { side: Side::System, defect })?;
        let reference = match self.reference {
            Some(driver) => {
                let started = {
                    let _guard = done.enter(Doing::Starting(Side::Reference));
                    driver.start().await
                };
                match started {
                    Ok(session) => ReferenceSession::Active { driver, session },
                    Err(defect) => {
                        self.system.stop(system).await;
                        return Err(NoSession { side: Side::Reference, defect });
                    }
                }
            }
            None => ReferenceSession::None,
        };
        let mut sessions = Sessions {
            system,
            reference,
            clock: None,
            carried: CarriedContext::new(self.contexts, self.provided.clone()),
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
        sessions.reference.stop().await;
        Ok(())
    }

    async fn clocked(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        at: Timestamp,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let step = || vec![ScriptStep::Clock(at)];
        done.look(DriverProperty::SystemNeverDies);
        let set_sys = {
            let _guard = done.enter(Doing::Clock(Side::System, at));
            self.system.set_clock(&mut sessions.system, at).await
        };
        if let Err(defect) = set_sys {
            let detail = format!("the clock could not be set to {at}: {defect}");
            Self::found(done, DriverProperty::SystemNeverDies, Side::System, detail, step());
            return ControlFlow::Break(());
        }
        if let Some((reference, session)) = sessions.reference.active_mut() {
            done.look(DriverProperty::ReferenceNeverDies);
            let set_ref = {
                let _guard = done.enter(Doing::Clock(Side::Reference, at));
                reference.set_clock(session, at).await
            };
            if let Err(defect) = set_ref {
                let detail = format!("the reference's clock could not be set to {at}: {defect}");
                Self::found(
                    done,
                    DriverProperty::ReferenceNeverDies,
                    Side::Reference,
                    detail,
                    step(),
                );
                return ControlFlow::Break(());
            }
        }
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
        sessions.carried.update(self.contexts, &act.picks, &mut done.trace);
        let action = &self.actions[act.action];
        let command = &action.sending.key;
        let value = &action.sending.command;
        let what = || value.code().to_string();
        let when = || when_step(value);
        let services = &sessions.carried.services;
        let system = {
            let _guard = done.enter(Doing::Sending(Side::System, pick));
            self.system.send(&mut sessions.system, command, value, services).await
        };
        done.look(DriverProperty::SystemNeverDies);
        let reference = match sessions.reference.active_mut() {
            Some((reference, session)) => {
                done.look(DriverProperty::ReferenceNeverDies);
                let _guard = done.enter(Doing::Sending(Side::Reference, pick));
                Some(reference.send(session, command, value, services).await)
            }
            None => None,
        };
        let mut go = ControlFlow::Continue(());
        if let Exit::Die(defect) = &system {
            let detail = format!("{} died: {defect}", what());
            Self::found(done, DriverProperty::SystemNeverDies, Side::System, detail, when());
            go = ControlFlow::Break(());
        }
        if let Some(Exit::Die(defect)) = &reference {
            let detail = format!("the reference died on {}: {defect}", what());
            Self::found(done, DriverProperty::ReferenceNeverDies, Side::Reference, detail, when());
            go = ControlFlow::Break(());
        }
        if let (ControlFlow::Continue(()), Some(answer)) = (go, &reference) {
            done.look(DriverProperty::Conforms);
            if !same(&system, answer) {
                let asked = what();
                let detail = format!("they answer {asked} differently");
                let answered = Answered {
                    asked,
                    system: said(&system, "replied"),
                    reference: said(answer, "replied"),
                };
                Self::found_diverged(done, detail, sent(value, answer), answered);
                sessions.reference.diverge().await;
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
            let property = DriverProperty::Invariant(index);
            if (done.findings.iter()).any(|finding| finding.property == property) {
                continue;
            }
            let holds = || holds_step(claim);
            done.look(DriverProperty::SystemNeverDies);
            let checked = {
                let _guard = done.enter(Doing::Checking(index));
                let mut session = InSession {
                    driver: self.system,
                    session: &mut sessions.system,
                    services: &sessions.carried.services,
                };
                claim.check.run(&mut session).await
            };
            match checked {
                Ok(()) => done.look(property),
                Err(ProbeFailure::Violated(why)) => {
                    done.look(property);
                    Self::found(done, property, Side::System, why.to_string(), holds());
                }
                Err(ProbeFailure::Died(defect)) => {
                    let detail = format!("{} asked a query that died: {defect}", claim.name);
                    Self::found(
                        done,
                        DriverProperty::SystemNeverDies,
                        Side::System,
                        detail,
                        holds(),
                    );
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
        for (index, probe) in self.probes.iter().enumerate() {
            let Some((reference, session)) = sessions.reference.active_mut() else {
                break;
            };
            let what = || probe_said(probe);
            let page = probe.page.clone().unwrap_or_default();
            let services = &sessions.carried.services;
            let system = {
                let _guard = done.enter(Doing::Probing(Side::System, index));
                self.system
                    .query(&mut sessions.system, &probe.query, &probe.input, &page, services)
                    .await
            };
            done.look(DriverProperty::SystemNeverDies);
            let answer = {
                let _guard = done.enter(Doing::Probing(Side::Reference, index));
                reference.query(session, &probe.query, &probe.input, &page, services).await
            };
            done.look(DriverProperty::ReferenceNeverDies);
            let mut go = ControlFlow::Continue(());
            if let Exit::Die(defect) = &system {
                let detail = format!("{} died: {defect}", what());
                Self::found(
                    done,
                    DriverProperty::SystemNeverDies,
                    Side::System,
                    detail,
                    asked(probe, &answer),
                );
                go = ControlFlow::Break(());
            }
            if let Exit::Die(defect) = &answer {
                let detail = format!("the reference died on {}: {defect}", what());
                Self::found(
                    done,
                    DriverProperty::ReferenceNeverDies,
                    Side::Reference,
                    detail,
                    asked(probe, &system),
                );
                go = ControlFlow::Break(());
            }
            if go.is_break() {
                return go;
            }
            done.look(DriverProperty::Conforms);
            if !same(&system, &answer) {
                let question = what();
                let detail = format!("they answer {question} differently");
                let answered = Answered {
                    asked: question,
                    system: said(&system, "answered"),
                    reference: said(&answer, "answered"),
                };
                Self::found_diverged(done, detail, asked(probe, &answer), answered);
                sessions.reference.diverge().await;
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
                (side, value.code().to_string(), when_step(value))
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
        property: DriverProperty,
        side: Side,
        detail: String,
        ending: Vec<ScriptStep>,
    ) {
        let (commands, steps) = Self::story_parts(done, side, ending);
        done.findings.push(Finding {
            property,
            length: commands,
            detail,
            shown: Shown::Story(steps),
            out_of_order: false,
        });
    }

    fn found_diverged(
        done: &mut Done<Self>,
        detail: String,
        ending: Vec<ScriptStep>,
        answered: Answered,
    ) {
        let (commands, steps) = Self::story_parts(done, Side::Reference, ending);
        done.findings.push(Finding {
            property: DriverProperty::Conforms,
            length: commands,
            detail,
            shown: Shown::Diverged { steps, answered },
            out_of_order: false,
        });
    }

    fn story_parts(
        done: &Done<Self>,
        side: Side,
        ending: Vec<ScriptStep>,
    ) -> (usize, Vec<ScriptStep>) {
        let sends = ending.iter().any(|step| step.command().is_some());
        let done_sends = (done.trace.iter()).filter(|did| matches!(did, Did::Sent { .. })).count();
        (done_sends + usize::from(sends), story_of(&done.trace, side, ending))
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
