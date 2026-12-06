//! A spec's steps as they run against a driver, in one session: each
//! step's outcome held as a story's is, by the parts a story's run uses.

use crate::driver::{CommandRef, Driver};
use crate::dynamic::{Advance, ClockAt, Val};
use crate::message::Exit;
use crate::model::Services;
use crate::story::{
    Dialect, Outcome, QueryAnswer, Replies, StepFailed, StoryFailure, step_reports, summarize,
};

use super::probe::{InSession, ProbeCheck, held};
use super::step::{QueryStep, SpecStep};

/// Run a spec's steps in a fresh session of the driver: how it failed, if it did.
pub(super) async fn run_spec<D: Driver>(
    steps: &[SpecStep],
    driver: &D,
    dialect: &dyn Dialect,
) -> Result<(), StoryFailure> {
    let session = driver.start().await.map_err(|defect| {
        StoryFailure::of_run(format!("the driver could not start a session: {defect}"))
    })?;
    let mut run = SpecRun {
        driver,
        session,
        dialect,
        services: Services::default(),
        replies: Replies::default(),
    };
    run.steps(steps).await.map_err(|failure| {
        let reports = step_reports(
            &failure,
            steps
                .iter()
                .map(|step| (step.kind(), step.describe(dialect))),
        );
        StoryFailure::of_steps(failure, reports)
    })
}

/// What the steps of one run share.
struct SpecRun<'a, D: Driver> {
    driver: &'a D,
    session: D::Session,
    dialect: &'a dyn Dialect,
    /// The services provided so far, given to every command and query.
    services: Services,
    /// What the last command or query answered, for the steps after it to assert.
    replies: Replies,
}

impl<D: Driver> SpecRun<'_, D> {
    async fn steps(&mut self, steps: &[SpecStep]) -> Result<(), StepFailed> {
        for (index, step) in steps.iter().enumerate() {
            let at = index + 1;
            if !matches!(step, SpecStep::Rejected { .. })
                && let Some(unasserted) = self.replies.unasserted(self.dialect)
            {
                return Err(unasserted);
            }
            let kind = step.kind();
            let fail = move |message: String| StepFailed {
                step: at,
                message: format!("{kind}: {message}"),
                ..Default::default()
            };
            self.step(at, step, &fail).await?;
        }
        match self.replies.unasserted(self.dialect) {
            Some(unasserted) => Err(unasserted),
            None => Ok(()),
        }
    }

    async fn step(
        &mut self,
        at: usize,
        step: &SpecStep,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect;
        match step {
            SpecStep::Setup { command, value } => self.setup(command, value, fail).await,
            SpecStep::When { command, value } => self.when(at, command, value, fail).await,
            SpecStep::Replied { reply } => self.replies.replied(dialect, reply, fail),
            SpecStep::Rejected { rejection } => self.replies.rejected(dialect, rejection, fail),
            SpecStep::Query(query) => self.query(at, query, fail).await,
            SpecStep::Provide { key, value, .. } => {
                self.services.insert(key.clone(), value.clone());
                Ok(())
            }
            SpecStep::Clock { at } => self.clock(at, fail).await,
            SpecStep::Advance { by } => self.advance(by, fail).await,
            SpecStep::Holds { name, check } => self.holds(name, check, fail).await,
        }
    }

    async fn setup(
        &mut self,
        command: &CommandRef,
        value: &Val,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let sent = (self.driver)
            .send(&mut self.session, command, value, &self.services)
            .await;
        match sent {
            Exit::Success(_) => {
                self.replies.forget();
                Ok(())
            }
            Exit::Failure(rejection) => Err(fail(format!(
                "{} was rejected with {}",
                command.name(),
                self.dialect.show(&rejection)
            ))
            .compared(
                "accepted",
                format!("rejected {}", summarize(self.dialect, &rejection)),
            )),
            Exit::Die(defect) => Err(fail(format!("{} died: {defect}", command.name()))),
        }
    }

    async fn when(
        &mut self,
        at: usize,
        command: &CommandRef,
        value: &Val,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let sent = (self.driver)
            .send(&mut self.session, command, value, &self.services)
            .await;
        let outcome = match sent {
            Exit::Success(reply) => Outcome::Accepted(reply),
            Exit::Failure(rejection) => Outcome::Rejected(rejection),
            Exit::Die(defect) => {
                return Err(fail(format!("{} died: {defect}", command.name())));
            }
        };
        self.replies.sent(at, outcome);
        Ok(())
    }

    async fn query(
        &mut self,
        at: usize,
        step: &QueryStep,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let page = step.page.clone().unwrap_or_default();
        let answer = (self.driver)
            .query(
                &mut self.session,
                &step.query,
                &step.input,
                &page,
                &self.services,
            )
            .await;
        let asked = QueryAnswer {
            query: step.query.name(),
            input: &step.input,
            answer,
            expect: &step.expect,
        };
        self.replies.asked(self.dialect, at, asked, fail)
    }

    async fn holds(
        &mut self,
        name: &str,
        check: &ProbeCheck,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let session = InSession {
            driver: self.driver,
            session: &mut self.session,
            services: &self.services,
        };
        match held(check, session).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(why)) => Err(fail(format!("{name} does not hold: {why}"))),
            Err(defect) => Err(fail(format!("{name} asked a query that died: {defect}"))),
        }
    }

    async fn clock(
        &mut self,
        at: &ClockAt,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let at = match at {
            ClockAt::At(at) => *at,
            ClockAt::Invalid(text) => return Err(fail(format!("{text} is not a time"))),
        };
        (self.driver)
            .set_clock(&mut self.session, at)
            .await
            .map_err(|defect| fail(defect.to_string()))
    }

    async fn advance(
        &mut self,
        by: &Advance,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let by = match by {
            Advance::By(by) => *by,
            Advance::Back(_) => {
                return Err(fail(format!(
                    "the clock only moves forward, not by {}",
                    by.describe()
                )));
            }
            Advance::Invalid(text) => return Err(fail(format!("{text} is not a duration"))),
        };
        (self.driver)
            .advance(&mut self.session, by)
            .await
            .map_err(|defect| fail(defect.to_string()))
    }
}
