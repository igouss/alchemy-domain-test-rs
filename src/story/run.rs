use crate::domain::Services;
use crate::runtime::{AnyStream, RunStatus, Scheduler, Shared};
use crate::time::{ClockAt, Timestamp, millis};
use crate::value::{Opaque, brief, summarize_all, tag_of};
use std::any::TypeId;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::{
    Config, Op, Outcome, Provider, Sent, Step, StepFailed, named, settle, shown, shown_events,
};

#[expect(
    clippy::too_many_lines,
    reason = "one arm per kind of step, over the state the steps share: split up, each arm would take that state as arguments"
)]
pub(super) async fn run_steps(
    rt: &Shared,
    config: &Config,
    steps: &[Step],
    scheduler: &RefCell<dyn Scheduler + '_>,
    touched: &mut Vec<String>,
) -> Result<(), StepFailed> {
    let mut cursors: HashMap<String, usize> = HashMap::new();
    // The step that committed each event, in the order of the runtime's commits.
    let mut committed_at: Vec<usize> = Vec::new();
    let mut last: Option<Outcome> = None;
    let mut unasserted: Option<(usize, Rc<dyn Opaque>)> = None;
    let mut provided = Services::default();
    // What `provide_with` computes at each `when`, by the service's type.
    let mut computed: Vec<(TypeId, &'static str, Provider)> = Vec::new();
    let mut asserted_deaths: HashSet<(String, String)> = HashSet::new();
    let stubbed = |op: &Op| config.wiring.stubbed.contains(&op.id);
    let not_asserted = |(step, rejection): &(usize, Rc<dyn Opaque>)| StepFailed {
        step: *step,
        message: format!(
            "the command was rejected with {}, which no step asserts",
            tag_of(rejection)
        ),
        detail: Some(format!("rejected {}", brief(rejection))),
        ..Default::default()
    };
    let mut touch = |name: String| {
        if !touched.contains(&name) {
            touched.push(name);
        }
    };

    for (index, s) in steps.iter().enumerate() {
        let step = index + 1;
        {
            let commits = rt.borrow().commits.len();
            committed_at.resize(commits, index);
        }
        let fail = |message: String| StepFailed {
            step,
            message: format!("{}: {message}", s.kind()),
            ..Default::default()
        };
        if let Some(rejected) = &unasserted
            && !matches!(s, Step::Rejected { .. })
        {
            return Err(not_asserted(rejected));
        }
        match s {
            Step::Clock { at } => {
                let at = match at {
                    ClockAt::At(at) => at.0,
                    ClockAt::Invalid(text) => return Err(fail(format!("{text} is not a time"))),
                };
                // Once a step has run at the current time, the clock only moves forward.
                let started = steps[..index].iter().any(|earlier| {
                    !matches!(earlier, Step::Provide { .. } | Step::ProvideWith { .. })
                });
                let now = rt.borrow().now;
                if started && at < now {
                    let (now, at) = (Timestamp(now).to_iso(), Timestamp(at).to_iso());
                    return Err(
                        fail(format!("the clock cannot move back, from {now} to {at}"))
                            .compared(format!("{now} or later"), at),
                    );
                }
                rt.borrow_mut().now = at;
                // Scheduled commands that are now due fire, and their policies run.
                settle(rt, scheduler, step).await?;
            }
            Step::Advance { by } => {
                {
                    let mut inner = rt.borrow_mut();
                    inner.now = inner.now.saturating_add(millis(*by));
                }
                settle(rt, scheduler, step).await?;
            }
            Step::Provide { id, value, .. } => {
                computed.retain(|(other, _, _)| other != id);
                provided.insert(*id, value.clone());
            }
            Step::ProvideWith { service, id, make } => {
                computed.retain(|(other, _, _)| other != id);
                computed.push((*id, service, make.clone()));
                provided.remove(*id);
            }
            Step::Given { stream, commit, .. } => {
                touch(stream.name());
                config.model.0.defined(stream.aggregate).map_err(fail)?;
                let length = commit(&mut rt.borrow_mut());
                cursors.insert(stream.name(), length);
                settle(rt, scheduler, step).await?;
            }
            Step::When { command } => {
                let (aggregate, id) = (command.aggregate(), command.instance());
                touch(format!("{aggregate}/{id}"));
                if let Some(problem) = command.undefined(&config.model.0) {
                    return Err(fail(problem));
                }
                let mut services = provided.clone();
                let sent = Sent {
                    command: command.name(),
                    aggregate,
                    id: &id,
                    payload: command.payload(),
                };
                for (id, service, make) in &computed {
                    match make(&sent) {
                        Ok(value) => services.insert(*id, value),
                        Err(error) => {
                            return Err(fail(format!("{service} could not be provided: {error}")));
                        }
                    }
                }
                let outcome = command
                    .send(rt, &format!("story:{step}"), &services)
                    .map_err(fail)?;
                if let Outcome::Rejected(rejection) = &outcome {
                    unasserted = Some((step, rejection.clone()));
                }
                last = Some(outcome);
                settle(rt, scheduler, step).await?;
            }
            Step::Then {
                stream,
                events: expected,
            } => {
                let name = stream.name();
                touch(name.clone());
                let inner = rt.borrow();
                let data = inner.stream(&name);
                let length = data.map_or(0, AnyStream::len);
                let from = cursors.get(&name).copied().unwrap_or(0).min(length);
                let count = expected.count();
                if !expected.is_nothing() && count == 0 {
                    return Err(fail("expected events, got only empty any_order/in_order groups; assert nothing new with then_nothing(ref)".to_string()));
                }
                if expected.matches(data, from, true) && (count > 0 || from == length) {
                    cursors.insert(name, from + count);
                    continue;
                }
                let got: Vec<String> = (from..length)
                    .filter_map(|at| Some(format!("{:?}", data?.event(at))))
                    .collect();
                let failed = |message: String| {
                    StepFailed {
                        step,
                        message,
                        ..Default::default()
                    }
                    .compared(
                        shown_events(&**expected),
                        summarize_all(&got, "nothing new"),
                    )
                    .labelled(name.clone())
                };
                let got = format!("[{}]", got.join(", "));
                if count == 0 {
                    return Err(failed(format!(
                        "Then: expected no new events on {name}, got {got}"
                    )));
                }
                // The right events in an order the step rules out: say so when
                // different commands wrote them in one step, as concurrent
                // reactions (policies, saga steps) do.
                let window = from..length.min(from + count);
                let writers: HashSet<&str> = window
                    .clone()
                    .filter_map(|at| Some(data?.command_id(at)))
                    .collect();
                let at = inner.stream_at(&name);
                let written_in: HashSet<usize> = window
                    .map(|event| {
                        inner
                            .commits
                            .iter()
                            .position(|commit| Some(commit.0) == at && commit.1 == event)
                            .and_then(|c| committed_at.get(c))
                            .copied()
                            .unwrap_or(step)
                    })
                    .collect();
                let hint = if expected.matches(data, from, false)
                    && writers.len() > 1
                    && written_in.len() == 1
                {
                    format!(
                        "\n  The same events, in another order. {} different commands wrote them in step {}; if the model does not order them, wrap them in any_order(...)",
                        writers.len(),
                        written_in.iter().next().copied().unwrap_or(step)
                    )
                } else {
                    String::new()
                };
                return Err(failed(format!(
                    "Then: on {name}\n  expected [{}]\n  actual   {got}{hint}",
                    expected.show()
                )));
            }
            Step::Rejected { rejection } => {
                let actual = match &last {
                    Some(Outcome::Rejected(actual)) => actual,
                    Some(Outcome::Accepted(reply)) => {
                        return Err(fail(
                            "expected a rejection, the command was accepted".to_string(),
                        )
                        .compared(brief(rejection), format!("accepted {}", brief(reply))));
                    }
                    None => {
                        return Err(fail(
                            "expected a rejection, the command was never sent".to_string(),
                        )
                        .compared(brief(rejection), "never sent"));
                    }
                };
                if !rejection.same(&**actual) {
                    return Err(fail(format!("expected {rejection:?}, got {actual:?}"))
                        .compared(brief(rejection), brief(actual)));
                }
                unasserted = None;
            }
            Step::Replied { reply } => {
                let Some(Outcome::Accepted(actual)) = &last else {
                    return Err(fail("the last command was not accepted".to_string()));
                };
                if !reply.same(&**actual) {
                    return Err(fail(format!("expected {reply:?}, got {actual:?}"))
                        .compared(brief(reply), brief(actual)));
                }
            }
            Step::State { stream, check } => {
                let name = stream.name();
                touch(name.clone());
                let def = config.model.0.defined(stream.aggregate).map_err(fail)?;
                let inner = rt.borrow();
                match inner.stream(&name) {
                    Some(data) => check.verify(&name, data.state(), fail)?,
                    None => check.verify(&name, &*(def.initial)(), fail)?,
                }
            }
            Step::View { view, key, check } => {
                let label = format!("{view}({key})");
                if config.model.0.view(view).is_none() {
                    return Err(fail(format!(
                        "{view} is not a view of the model {}",
                        config.model.0.name
                    )));
                }
                let inner = rt.borrow();
                let current = inner.views.get(&(*view, key.clone()));
                match (check, current) {
                    (None, None) => {}
                    (None, Some(state)) => {
                        return Err(
                            fail(format!("expected {label} to not exist, got {state:?}"))
                                .compared("none", brief(state))
                                .labelled(label),
                        );
                    }
                    (Some(check), Some(state)) => check.verify(&label, &**state, fail)?,
                    (Some(check), None) => {
                        return Err(fail(format!("{label} does not exist"))
                            .compared(check.expected(), "none")
                            .labelled(label));
                    }
                }
            }
            Step::Call { op, matches } => {
                let name = op.name();
                let mut inner = rt.borrow_mut();
                let inner = &mut *inner;
                if let Some(tag) = &op.tag {
                    if named(&inner.observed, tag) {
                        return Err(fail(format!("\"{tag}\" already names a call")));
                    }
                    if named(&inner.calls, tag) {
                        return Err(fail(format!("\"{tag}\" already names a pending call")));
                    }
                }
                // Calls are kept in the order they were made: each is matched once, earliest first.
                if stubbed(op) {
                    op.check(&mut inner.calls, &**matches).map_err(|pending| {
                        fail(format!(
                            "no unmatched pending call to {name} passes the check; pending: {pending}"
                        ))
                    })?;
                } else {
                    op.check(&mut inner.observed, &**matches).map_err(|made| {
                        fail(format!(
                            "no unmatched call to {name} passes the check; made: {made}"
                        ))
                    })?;
                }
            }
            Step::Answer { op, answer } => {
                let name = op.name();
                if !stubbed(op) {
                    return Err(fail(format!(
                        "{name} is not stubbed, so its calls run for real; assert how one ended with returned or failed"
                    )));
                }
                {
                    let mut inner = rt.borrow_mut();
                    let at = op.find(&inner.calls, "pending", "answer").map_err(fail)?;
                    let call = inner.calls.remove(at);
                    *call.how.slot.borrow_mut() = Some(answer.clone());
                    inner.wake(call.how.task);
                }
                settle(rt, scheduler, step).await?;
            }
            Step::Returned { op, expected } => {
                let name = op.name();
                if stubbed(op) {
                    return Err(fail(format!(
                        "{name} is stubbed; answer its calls with succeed, fail or die"
                    )));
                }
                let mut inner = rt.borrow_mut();
                let at = op
                    .find(&inner.observed, "unasserted", "assert")
                    .map_err(fail)?;
                let call = &inner.observed[at];
                let Some(actual) = &call.how.exit else {
                    return Err(fail(format!("{} has not ended", call.shown())));
                };
                if !expected.same(&**actual) {
                    return Err(fail(format!(
                        "{}\n  expected {expected:?}\n  actual   {actual:?}",
                        call.shown()
                    )));
                }
                inner.observed.remove(at);
            }
            Step::Start { saga, start, .. } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                start(rt, &provided);
                settle(rt, scheduler, step).await?;
            }
            Step::Signal {
                saga,
                key,
                signal,
                value,
            } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                rt.borrow_mut().signal(saga, key, signal, value.clone());
                settle(rt, scheduler, step).await?;
            }
            Step::Saga {
                saga, key, check, ..
            } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                let run = ((*saga).to_string(), key.clone());
                let inner = rt.borrow();
                let actual = inner.sagas.get(&run);
                if let Err((expected, actual)) = check(actual) {
                    return Err(fail(format!(
                        "{saga}\n  expected {expected}\n  actual   {actual}"
                    )));
                }
                if matches!(actual, Some(RunStatus::Died(_))) {
                    asserted_deaths.insert(run);
                }
            }
        }
    }

    if let Some(rejected) = &unasserted {
        return Err(not_asserted(rejected));
    }
    let inner = rt.borrow();
    let at_end = |message: String| StepFailed {
        step: steps.len(),
        at_end: true,
        message,
        ..Default::default()
    };
    if let Some(death) = inner
        .deaths
        .iter()
        .find(|death| !asserted_deaths.contains(&(death.saga.clone(), death.key.clone())))
    {
        return Err(at_end(format!(
            "saga {} run {} died with {}, which no step asserts",
            death.saga, death.key, death.defect
        )));
    }
    if !inner.observed.is_empty() {
        return Err(at_end(format!(
            "real external system calls no step asserts (use call, then returned or failed): [{}]",
            shown(&inner.observed)
        )));
    }
    if !inner.calls.is_empty() {
        return Err(at_end(format!(
            "unanswered external system calls at the end of the story: [{}]",
            shown(&inner.calls)
        )));
    }
    committed_at.resize(inner.commits.len(), steps.len());
    // Every committed event past its stream's cursor is one no `then` asserts.
    let mut loose: Vec<String> = Vec::new();
    for (at, stream) in inner.streams.iter().enumerate() {
        let name = format!("{}/{}", stream.aggregate(), stream.id());
        let from = cursors.get(&name).copied().unwrap_or(0);
        if stream.len() <= from {
            continue;
        }
        touch(name.clone());
        let rest: Vec<String> = (from..stream.len())
            .map(|at| format!("{:?}", stream.event(at)))
            .collect();
        let first = inner
            .commits
            .iter()
            .position(|commit| *commit == (at, from))
            .and_then(|c| committed_at.get(c));
        loose.push(format!(
            "{name}: {}{}",
            summarize_all(&rest, "nothing new"),
            first.map_or(String::new(), |step| format!(" (from step {step})"))
        ));
    }
    if !loose.is_empty() {
        return Err(StepFailed {
            detail: Some(loose.join("\n")),
            ..at_end(format!(
                "committed events no step asserts (assert them with then): {}",
                loose.join("; ")
            ))
        });
    }
    Ok(())
}
