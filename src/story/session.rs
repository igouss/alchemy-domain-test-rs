//! A story's steps as they run on a driver, in one session: each step's
//! outcome held as the run in memory holds it, by the parts it uses.

use crate::driver::Driver;
use crate::dynamic::Advance;
use crate::message::Exit;
use crate::model::Services;
use crate::time::ClockAt;
use std::mem;

use super::{
    Carried, DynStory, InSession, Outcome, ProbeCheck, QueryAnswer, QueryStep, Replies, Sending,
    Step, StepFailed, StoryFailure, check_holds, failing, step_reports, with_carried,
};

/// Run a story's steps in a fresh session of the driver: how it failed, if it did.
pub(crate) async fn run_session<D: Driver>(
    story: &DynStory,
    driver: &D,
) -> Result<(), StoryFailure> {
    let session = driver.start().await.map_err(|defect| {
        StoryFailure::of_run(format!("the driver could not start a session: {defect}"))
    })?;
    let mut run = SessionRun {
        driver,
        session,
        story,
        services: Services::default(),
        replies: Replies::default(),
    };
    run.steps().await.map_err(|failure| {
        let dialect = &*story.dialect;
        let steps = story.steps.iter().map(|step| (step.kind(), step.describe(dialect)));
        let reports = step_reports(&failure, steps);
        StoryFailure::of_steps(failure, reports)
    })
}

/// What the steps of one run share.
struct SessionRun<'a, D: Driver> {
    driver: &'a D,
    session: D::Session,
    story: &'a DynStory,
    /// The services provided so far, given to every command and query.
    services: Services,
    /// What the last command or query answered, for the steps after it to assert.
    replies: Replies,
}

impl<D: Driver> SessionRun<'_, D> {
    async fn steps(&mut self) -> Result<(), StepFailed> {
        let dialect = &*self.story.dialect;
        for (index, step) in self.story.steps.iter().enumerate() {
            let at = index + 1;
            (self.replies).before_step(dialect, matches!(step, Step::Rejected { .. }))?;
            self.step(at, step, &failing(at, step.kind())).await?;
        }
        match self.replies.unasserted(dialect) {
            Some(unasserted) => Err(unasserted),
            None => Ok(()),
        }
    }

    async fn step(
        &mut self,
        at: usize,
        step: &Step,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let dialect = &*self.story.dialect;
        match step {
            Step::When { command, command_id: None, carried: None } => {
                self.when(at, command, None, fail).await
            }
            Step::When { command, command_id: None, carried: Some(Carried::Value(carried)) } => {
                self.when(at, command, Some(carried), fail).await
            }
            Step::Replied { reply } => self.replies.replied(dialect, reply, fail),
            Step::Rejected { rejection } => self.replies.rejected(dialect, rejection, fail),
            Step::Query(query) => self.query(at, query, fail).await,
            Step::Carry { contexts, shown: Some(_), beside: true, .. } => {
                self.services = mem::take(&mut self.services).overlaid(contexts);
                Ok(())
            }
            Step::Carry { contexts, shown: Some(_), .. } => {
                self.services = contexts.clone();
                Ok(())
            }
            Step::Clock { at } => self.clock(at, fail).await,
            Step::Advance { by } => self.advance(by, fail).await,
            Step::Holds { name, check, .. } => self.holds(name, check, fail).await,
            inside => Err(fail(format!(
                "only the model in memory runs this step: it looks inside the model, and a driver shows only what a client sees ({})",
                inside.describe(dialect)
            ))),
        }
    }

    async fn when(
        &mut self,
        at: usize,
        command: &Sending,
        carried: Option<&Services>,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let Sending { key, command } = command;
        let services = with_carried(&self.services, carried);
        let sent = (self.driver).send(&mut self.session, key, command, &services).await;
        let outcome = match sent {
            Exit::Success(reply) => Outcome::Accepted(reply),
            Exit::Failure(rejection) => Outcome::Rejected(rejection),
            Exit::Die(defect) => return Err(fail(format!("{} died: {defect}", key.name()))),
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
        let services = with_carried(&self.services, step.carried.as_ref());
        let answer = (self.driver)
            .query(&mut self.session, &step.query, &step.input, &page, &services)
            .await;
        let asked = QueryAnswer {
            what: format!("the query {}", step.query.name()),
            query: step.query.name(),
            input: &step.input,
            answer,
            expect: &step.expect,
        };
        self.replies.asked(&*self.story.dialect, at, asked, fail)
    }

    async fn holds(
        &mut self,
        name: &str,
        check: &ProbeCheck,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let mut session =
            InSession { driver: self.driver, session: &mut self.session, services: &self.services };
        check_holds(name, check, &mut session).await.map_err(fail)
    }

    async fn clock(
        &mut self,
        at: &ClockAt,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let at = at.time().map_err(fail)?;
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
        let by = by.forward().map_err(fail)?;
        (self.driver)
            .advance(&mut self.session, by)
            .await
            .map_err(|defect| fail(defect.to_string()))
    }
}
