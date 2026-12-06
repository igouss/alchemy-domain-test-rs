//! Scheduled commands: the schedule is the policy's child, and the decide it
//! falls due as starts a trace of its own, linked to it, in the same flow.

use super::*;
use alchemy_domain_test::telemetry::{Counter, SpanKind};
use std::time::Duration;

fn requested(
    story: &Story,
) -> alchemy_domain_test::story::Scenario<alchemy_domain_test::story::After<RequestStatement>> {
    story
        .scenario()
        .when(RequestStatement {
            account_id: "a-1".into(),
        })
        .then(&Statement::at("a-1"), [StatementEvent::StatementRequested])
}

#[test]
fn a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace() {
    let (story, recorder) = traced();
    requested(&story)
        .advance(Duration::from_hours(24))
        .then(&Statement::at("a-1"), [StatementEvent::StatementSent])
        .check();

    let request = one(&recorder, "Domain.decide Statement.RequestStatement");
    let policy = one(&recorder, "Domain.policy StatementDelivery");
    let scheduled = one(&recorder, "Domain.schedule Statement.SendStatement");
    let sent = one(&recorder, "Domain.decide Statement.SendStatement");

    assert_eq!(parent(&policy), Some(&request.context));
    assert_eq!(
        (scheduled.kind, parent(&scheduled)),
        (SpanKind::Client, Some(&policy.context))
    );
    let command_id = "policy StatementDelivery ← StatementRequested (Statement/a-1#1):1";
    assert_eq!(
        scheduled.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Statement".into()),
            (DomainAttribute::CommandId.into(), command_id.into()),
            (DomainAttribute::CorrelationId.into(), "story:1".into()),
        ]
    );
    // Decided a day later, in a trace of its own, linked to the schedule.
    assert_eq!(parent(&sent), None);
    assert_ne!(sent.context.trace_id, request.context.trace_id);
    assert_eq!(linked(&sent), [&scheduled.context]);
    assert_eq!(sent.links[0].attributes, Vec::new());
    assert_eq!(
        sent.start.millis() - scheduled.start.millis(),
        24 * 3600 * 1000
    );
    // Still the same flow, under the scheduled command's id.
    assert_eq!(
        text(&sent, DomainAttribute::CorrelationId).as_deref(),
        Some("story:1")
    );
    assert_eq!(
        text(&sent, DomainAttribute::CommandId).as_deref(),
        Some(command_id)
    );
    all_ended_well(&recorder);
}

#[test]
fn a_scheduled_command_falls_due_with_no_send() {
    let (story, recorder) = traced();
    requested(&story)
        .advance(Duration::from_hours(24))
        .then(&Statement::at("a-1"), [StatementEvent::StatementSent])
        .check();

    // Upstream's timer commits it on the server: there is no client to send it.
    assert_eq!(
        recorder.named("Domain.send Statement.SendStatement"),
        Vec::new()
    );
    let sent = [
        (DomainAttribute::Aggregate, "Statement"),
        (DomainAttribute::Command, "SendStatement"),
        (DomainAttribute::Outcome, "accepted"),
    ];
    assert_eq!(recorder.counter(Counter::Commands, &sent), 1);
}

#[test]
fn an_unschedule_is_the_policys_child() {
    let (story, recorder) = traced();
    requested(&story)
        .when(CancelStatement {
            account_id: "a-1".into(),
        })
        .then(&Statement::at("a-1"), [StatementEvent::StatementCancelled])
        .advance(Duration::from_hours(24))
        .then_nothing(&Statement::at("a-1"))
        .check();

    let cancel = one(&recorder, "Domain.decide Statement.CancelStatement");
    let unscheduled = one(&recorder, "Domain.unschedule Statement");
    let policy = recorder
        .named("Domain.policy StatementDelivery")
        .into_iter()
        .find(|policy| parent(policy) == Some(&cancel.context))
        .expect("the policy's reaction to the cancellation");
    assert_eq!(
        (unscheduled.kind, parent(&unscheduled)),
        (SpanKind::Client, Some(&policy.context))
    );
    assert_eq!(
        unscheduled.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Statement".into()),
            (DomainAttribute::Id.into(), "a-1".into()),
            (DomainAttribute::CommandId.into(), "delivery".into()),
        ]
    );
    assert_eq!(
        recorder.named("Domain.decide Statement.SendStatement"),
        Vec::new()
    );
    all_ended_well(&recorder);
}
