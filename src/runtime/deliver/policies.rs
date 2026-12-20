//! Delivery to policies: a reaction per key the trigger goes to.

use crate::block::Name;
use crate::dynamic::{OperationRef, PolicyHandler, TriggerVal};
use crate::model::Services;
use crate::runtime::{
    Consumer, DeliveryAttempt, DeliveryId, Effects, EffectsOwner, Inner, LocalFut, Run,
    RunTelemetry, Shared, TaskKey, TaskSpan, Within,
};
use crate::telemetry::{DomainAttribute, SpanKind, SpanName, SpanStart};
use crate::verify::RepeatedCall;
use crate::view::To;
use std::cell::Cell;
use std::rc::Rc;

use super::{Delivery, keyed};

impl Inner {
    /// Queue a policy's reaction to one delivery of one of its sources: a
    /// task per key and route it goes to, none when it does not react. The
    /// routes to one key share one span (upstream's one per delivery and key).
    pub(super) fn react(&mut self, rt: &Run, p: usize, s: usize, delivery: &Delivery) {
        let setup = &rt.setup;
        let policy = &setup.model.policies[p];
        let source = &policy.sources[s];
        if !source.on.holds(delivery.event.tag()) {
            return;
        }
        match rt.answered((source.reacts)(&delivery.event)) {
            Some(true) => {}
            Some(false) | None => return,
        }
        let trigger = TriggerVal {
            key: delivery.source.key().to_string(),
            route: None,
            source: delivery.source.clone(),
            event: delivery.event.clone(),
            state: delivery.state.clone(),
            envelope: delivery.envelope_buf(),
        };
        let Some(targets) = rt.answered((source.keys)(&trigger)) else {
            return;
        };
        // The source's id, unless the policy keys its triggers otherwise.
        let source_id = delivery.source.key();
        let records = setup.telemetry.records();
        let mut spans: Vec<(String, Option<Rc<TaskSpan>>)> = Vec::new();
        for To { key, route } in targets {
            let span = if !records {
                None
            } else if let Some((_, span)) = spans.iter().find(|(spanned, _)| *spanned == key) {
                span.clone()
            } else {
                let span = reaction_span(&setup.telemetry, &policy.name, &key, delivery);
                spans.push((key.clone(), span.clone()));
                span
            };
            let base: Rc<str> = format!(
                "policy {}{} ← {} ({}#{})",
                policy.name,
                keyed(&key, route.as_deref(), source_id),
                delivery.event.tag(),
                delivery.stream,
                delivery.seq
            )
            .into();
            let reacting = Reacting {
                handler: setup.handlers.policies[p].clone(),
                source: s,
                policy: policy.name.clone(),
                delivery: delivery.id.clone(),
                trigger: TriggerVal { key, route, ..trigger.clone() },
                base,
                span,
                correlation: delivery.cause.correlation_id.clone(),
                attempt: DeliveryAttempt::First,
            };
            reacting.spawn(self);
        }
    }
}

/// A policy's reaction to one delivery of an event for one key, as its task runs it. With
/// `redeliver`, one that called an external system or had a command refused is run again once
/// it ends, under the same command ids: what it sent and was taken is taken once.
struct Reacting {
    handler: PolicyHandler,
    source: usize,
    policy: Name,
    delivery: Rc<DeliveryId>,
    trigger: TriggerVal,
    /// Its label, which the ids of what it sends derive from.
    base: Rc<str>,
    span: Option<Rc<TaskSpan>>,
    /// The flow of what it reacts to, which what it sends belongs to.
    correlation: Rc<str>,
    attempt: DeliveryAttempt,
}

impl Reacting {
    fn spawn(self, inner: &mut Inner) {
        let label: Rc<str> = match self.attempt {
            DeliveryAttempt::First => self.base.clone(),
            DeliveryAttempt::Redelivery => {
                format!("{}, handling its event again", self.base).into()
            }
        };
        let key: Rc<str> = self.trigger.key.as_str().into();
        let task = TaskKey::Policy {
            policy: self.policy.clone(),
            key,
            route: self.trigger.route.clone(),
            delivery: self.delivery.clone(),
            attempt: self.attempt,
        };
        let span = self.span.clone();
        inner.spawn(label, task, span, Box::new(move |rt: &Shared| self.run(rt)));
    }

    fn run(self, rt: &Shared) -> LocalFut {
        let within = Within {
            span: self.span.as_ref().and_then(|span| span.active()),
            host: None,
            correlation: Some(self.correlation.clone()),
        };
        if !rt.setup.wiring.redeliver {
            let cx = Effects::new(
                rt.clone(),
                Services::default(),
                self.base.clone(),
                EffectsOwner::Policy { handling: None },
                within,
            );
            return (self.handler)(self.source, cx, self.trigger);
        }
        let handling = Rc::new(match self.attempt {
            DeliveryAttempt::First => Handling::First { may_differ: Cell::new(false) },
            DeliveryAttempt::Redelivery => Handling::Redelivery { policy: self.policy.clone() },
        });
        let cx = Effects::new(
            rt.clone(),
            Services::default(),
            self.base.clone(),
            EffectsOwner::Policy { handling: Some(handling.clone()) },
            within,
        );
        let reaction = (self.handler)(self.source, cx, self.trigger.clone());
        let rt = rt.clone();
        Box::pin(async move {
            reaction.await;
            if handling.should_redeliver() {
                Reacting { attempt: DeliveryAttempt::Redelivery, ..self }
                    .spawn(&mut rt.state_mut());
            }
        })
    }
}

/// A policy's handling of one delivery of an event, as `redeliver` follows it.
pub(crate) enum Handling {
    /// First delivery: notes whether it called an external system or had a
    /// command refused, in which case handling it again may do otherwise.
    First { may_differ: Cell<bool> },
    /// Second delivery: each external call it makes is recorded as repeated.
    Redelivery { policy: Name },
}

impl Handling {
    pub(crate) fn called(&self, rt: &Shared, operation: &OperationRef) {
        match self {
            Handling::First { may_differ } => may_differ.set(true),
            Handling::Redelivery { policy } => {
                let call = RepeatedCall {
                    system: operation.key.system().clone(),
                    operation: operation.key.name().clone(),
                    policy: policy.clone(),
                };
                let repeated = &mut rt.state_mut().repeated;
                if !repeated.contains(&call) {
                    repeated.push(call);
                }
            }
        }
    }

    pub(crate) fn refused(&self) {
        if let Handling::First { may_differ } = self {
            may_differ.set(true);
        }
    }

    fn should_redeliver(&self) -> bool {
        matches!(self, Handling::First { may_differ } if may_differ.get())
    }
}

/// The span of a policy's reaction to one delivery for one key (upstream's
/// `policyKit.run`, Kernel.ts): it continues the commit's trace.
fn reaction_span(
    telemetry: &Rc<RunTelemetry>,
    policy: &Name,
    key: &str,
    delivery: &Delivery,
) -> Option<Rc<TaskSpan>> {
    if !telemetry.records() {
        return None;
    }
    let consumer = Consumer::Policy { policy: policy.clone(), committed: delivery.at };
    let name = policy.clone();
    let key = key.to_string();
    let delivery = delivery.clone();
    TaskSpan::new(telemetry, consumer, move |at| {
        let mut attributes = vec![
            (DomainAttribute::Policy.into(), name.to_cow().into()),
            (DomainAttribute::Key.into(), key.into()),
        ];
        attributes.extend(delivery.attributes());
        SpanStart {
            name: SpanName::Policy(name),
            kind: SpanKind::Consumer,
            parent: delivery.cause.trace.clone(),
            links: Vec::new(),
            attributes,
            at,
        }
    })
}
