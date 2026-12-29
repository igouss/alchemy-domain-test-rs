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
use super::runs::{Act, DriverProperty, DriverRuns, Shown};
use super::sessions::{CarriedContext, Doing, NoSession, ReferenceSession, Sessions, WhichAct};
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
        let (side, what, ending, in_pre) = self.panicked(done.doing.take());
        let (property, whose) = match side {
            Side::System => (DriverProperty::SystemNeverDies, ""),
            Side::Reference => (DriverProperty::ReferenceNeverDies, "the reference: "),
        };
        let detail = format!("{whose}{what} panicked: {why}");
        self.found(done, property, side, in_pre, detail, ending);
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
        let ran = crate::verify::unwinding(async {
            if self.checked(&mut sessions, true, done).await.is_break() {
                return;
            }
            for pick in 0..self.preamble_acts.len() {
                if self.run_act(&mut sessions, WhichAct::Preamble(pick), done).await.is_break() {
                    return;
                }
            }
            for &pick in picks {
                if self.run_act(&mut sessions, WhichAct::Search(pick), done).await.is_break() {
                    return;
                }
            }
        })
        .await;
        self.system.stop(sessions.system).await;
        sessions.reference.stop().await;
        if let Err(payload) = ran {
            std::panic::resume_unwind(payload);
        }
        Ok(())
    }

    fn act_of(&self, which: WhichAct) -> (&Act, &super::super::Action, bool) {
        match which {
            WhichAct::Preamble(i) => {
                let act = &self.preamble_acts[i];
                (act, &self.preamble[act.action], true)
            }
            WhichAct::Search(i) => {
                let act = &self.acts[i];
                (act, &self.actions[act.action], false)
            }
        }
    }

    async fn run_act(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        which: WhichAct,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let (_, action, in_pre) = self.act_of(which);
        if let Some(at) = action.at
            && sessions.clock.is_none_or(|clock| at > clock)
        {
            sessions.clock = Some(at);
            if self.clocked(sessions, at, in_pre, done).await.is_break()
                || self.checked(sessions, in_pre, done).await.is_break()
            {
                return ControlFlow::Break(());
            }
        }
        if self.sent(sessions, which, done).await.is_break()
            || self.checked(sessions, in_pre, done).await.is_break()
        {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    async fn clocked(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        at: Timestamp,
        in_pre: bool,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let step = || vec![ScriptStep::Clock(at)];
        done.look(DriverProperty::SystemNeverDies);
        let set_sys = {
            let _guard = done.enter(Doing::Clock(Side::System, at, in_pre));
            self.system.set_clock(&mut sessions.system, at).await
        };
        if let Err(defect) = set_sys {
            let detail = format!("the clock could not be set to {at}: {defect}");
            self.found(done, DriverProperty::SystemNeverDies, Side::System, in_pre, detail, step());
            return ControlFlow::Break(());
        }
        if let Some((reference, session)) = sessions.reference.active_mut() {
            done.look(DriverProperty::ReferenceNeverDies);
            let set_ref = {
                let _guard = done.enter(Doing::Clock(Side::Reference, at, in_pre));
                reference.set_clock(session, at).await
            };
            if let Err(defect) = set_ref {
                let detail = format!("the reference's clock could not be set to {at}: {defect}");
                self.found(
                    done,
                    DriverProperty::ReferenceNeverDies,
                    Side::Reference,
                    in_pre,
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
        which: WhichAct,
        done: &mut Done<Self>,
    ) -> ControlFlow<()> {
        let (act, action, in_pre) = self.act_of(which);
        sessions.carried.update(self.contexts, &act.picks, &mut done.trace);
        let command = &action.sending.key;
        let value = &action.sending.command;
        let what = || value.code().to_string();
        let when = || when_step(value);
        let services = &sessions.carried.services;
        let system = {
            let _guard = done.enter(Doing::Sending(Side::System, which));
            self.system.send(&mut sessions.system, command, value, services).await
        };
        done.look(DriverProperty::SystemNeverDies);
        let reference = match sessions.reference.active_mut() {
            Some((reference, session)) => {
                done.look(DriverProperty::ReferenceNeverDies);
                let _guard = done.enter(Doing::Sending(Side::Reference, which));
                Some(reference.send(session, command, value, services).await)
            }
            None => None,
        };
        let mut go = ControlFlow::Continue(());
        if let Exit::Die(defect) = &system {
            let detail = format!("{} died: {defect}", what());
            self.found(done, DriverProperty::SystemNeverDies, Side::System, in_pre, detail, when());
            go = ControlFlow::Break(());
        }
        if let Some(Exit::Die(defect)) = &reference {
            let detail = format!("the reference died on {}: {defect}", what());
            self.found(
                done,
                DriverProperty::ReferenceNeverDies,
                Side::Reference,
                in_pre,
                detail,
                when(),
            );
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
                self.found_diverged(done, in_pre, detail, sent(value, answer), answered);
                sessions.reference.diverge().await;
            }
        }
        done.trace.push(Did::Sent { command: value.clone(), system, reference });
        go
    }

    async fn checked(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        in_pre: bool,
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
                let _guard = done.enter(Doing::Checking(index, in_pre));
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
                    self.found(done, property, Side::System, in_pre, why.to_string(), holds());
                }
                Err(ProbeFailure::Died(defect)) => {
                    let detail = format!("{} asked a query that died: {defect}", claim.name);
                    self.found(
                        done,
                        DriverProperty::SystemNeverDies,
                        Side::System,
                        in_pre,
                        detail,
                        holds(),
                    );
                    return ControlFlow::Break(());
                }
            }
        }
        self.probed(sessions, in_pre, done).await
    }

    async fn probed(
        &self,
        sessions: &mut Sessions<'s, D::Session, R>,
        in_pre: bool,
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
                let _guard = done.enter(Doing::Probing(Side::System, index, in_pre));
                self.system
                    .query(&mut sessions.system, &probe.query, &probe.input, &page, services)
                    .await
            };
            done.look(DriverProperty::SystemNeverDies);
            let answer = {
                let _guard = done.enter(Doing::Probing(Side::Reference, index, in_pre));
                reference.query(session, &probe.query, &probe.input, &page, services).await
            };
            done.look(DriverProperty::ReferenceNeverDies);
            let mut go = ControlFlow::Continue(());
            if let Exit::Die(defect) = &system {
                let detail = format!("{} died: {defect}", what());
                self.found(
                    done,
                    DriverProperty::SystemNeverDies,
                    Side::System,
                    in_pre,
                    detail,
                    asked(probe, &answer),
                );
                go = ControlFlow::Break(());
            }
            if let Exit::Die(defect) = &answer {
                let detail = format!("the reference died on {}: {defect}", what());
                self.found(
                    done,
                    DriverProperty::ReferenceNeverDies,
                    Side::Reference,
                    in_pre,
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
                self.found_diverged(done, in_pre, detail, asked(probe, &answer), answered);
                sessions.reference.diverge().await;
                break;
            }
        }
        ControlFlow::Continue(())
    }

    /// What a panic while `doing` reports: on which side, said how, and
    /// the steps that do it again.
    fn panicked(&self, doing: Option<Doing>) -> (Side, String, Vec<ScriptStep>, bool) {
        match doing {
            None => (Side::System, "the sequence".to_string(), Vec::new(), true),
            Some(Doing::Starting(side)) => {
                (side, "starting a session".to_string(), Vec::new(), true)
            }
            Some(Doing::Clock(side, at, in_pre)) => {
                (side, format!("setting the clock to {at}"), vec![ScriptStep::Clock(at)], in_pre)
            }
            Some(Doing::Sending(side, which)) => {
                let (_, action, in_pre) = self.act_of(which);
                let value = &action.sending.command;
                (side, value.code().to_string(), when_step(value), in_pre)
            }
            Some(Doing::Checking(index, in_pre)) => {
                let claim = &self.invariants[index];
                (Side::System, format!("checking {}", claim.name), holds_step(claim), in_pre)
            }
            Some(Doing::Probing(side, index, in_pre)) => {
                let probe = &self.probes[index];
                (side, probe_said(probe), unasserted(probe), in_pre)
            }
        }
    }

    fn found(
        &self,
        done: &mut Done<Self>,
        property: DriverProperty,
        side: Side,
        in_pre: bool,
        detail: String,
        ending: Vec<ScriptStep>,
    ) {
        let (commands, picked, steps) = self.story_parts(done, side, in_pre, ending);
        done.findings.push(Finding {
            property,
            length: commands,
            picked,
            detail,
            shown: Shown::Story(steps),
            out_of_order: false,
        });
    }

    fn found_diverged(
        &self,
        done: &mut Done<Self>,
        in_pre: bool,
        detail: String,
        ending: Vec<ScriptStep>,
        answered: Answered,
    ) {
        let (commands, picked, steps) = self.story_parts(done, Side::Reference, in_pre, ending);
        done.findings.push(Finding {
            property: DriverProperty::Conforms,
            length: commands,
            picked,
            detail,
            shown: Shown::Diverged { steps, answered },
            out_of_order: false,
        });
    }

    fn story_parts(
        &self,
        done: &Done<Self>,
        side: Side,
        in_pre: bool,
        ending: Vec<ScriptStep>,
    ) -> (usize, usize, Vec<ScriptStep>) {
        let sends = ending.iter().any(|step| step.command().is_some());
        let done_sends = (done.trace.iter()).filter(|did| matches!(did, Did::Sent { .. })).count();
        let total = done_sends + usize::from(sends);
        let picked = if in_pre { 0 } else { total.saturating_sub(self.preamble_acts.len()) };
        (total, picked, story_of(&done.trace, side, ending))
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
