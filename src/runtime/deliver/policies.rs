//! Delivery to policies: a reaction per key the trigger goes to.

use crate::dynamic::{Name, TriggerVal};
use crate::model::{ModelDef, Services};
use crate::runtime::{Effects, Inner, Run, Serial, Shared, TaskKey, TaskSpan, Within};
use crate::telemetry::{DomainAttribute, SpanKind, SpanName, SpanStart};
use crate::view::To;
use std::rc::Rc;

use super::{Delivery, keyed};

impl Inner {
    /// Queue a policy's reaction to one delivery of one of its sources: a
    /// task per key and route it goes to, none when it does not react. The
    /// routes to one key share one span (upstream's one per delivery and key).
    pub(super) fn react(&mut self, model: &ModelDef, p: usize, s: usize, delivery: &Delivery) {
        let policy = &model.policies[p];
        let source = &policy.sources[s];
        if !source.on.holds(delivery.event.tag()) {
            return;
        }
        match self.answered((source.reacts)(&delivery.event)) {
            Some(true) => {}
            Some(false) | None => return,
        }
        let trigger = TriggerVal {
            key: delivery.source.key().to_string(),
            route: None,
            source: delivery.source.clone(),
            event: delivery.event.clone(),
            state: delivery.state.clone(),
            seq: delivery.seq,
            at: delivery.at,
            command_id: delivery.cause.command_id.clone(),
            correlation_id: delivery.cause.correlation_id.clone(),
        };
        let Some(targets) = self.answered((source.keys)(&trigger)) else {
            return;
        };
        // The source's id, unless the policy keys its triggers otherwise.
        let source_id = delivery.source.key();
        // The routes to one key share its span.
        let mut spans: Vec<(String, Option<Rc<TaskSpan>>)> = Vec::new();
        for To { key, route } in targets {
            let span = if let Some((_, span)) = spans.iter().find(|(spanned, _)| *spanned == key) {
                span.clone()
            } else {
                let span = self.reaction_span(&policy.name, &key, delivery);
                spans.push((key.clone(), span.clone()));
                span
            };
            let base = format!(
                "policy {}{} ← {} ({}#{})",
                policy.name,
                keyed(&key, route.as_deref(), source_id),
                delivery.event.tag(),
                delivery.stream,
                delivery.seq
            );
            // Triggers for one key run in order, one at a time.
            let serial = Serial {
                policy: policy.name.clone(),
                key: key.clone(),
            };
            let task = TaskKey::Policy {
                policy: policy.name.clone(),
                key: key.clone(),
                route: route.clone(),
                delivery: delivery.id.clone(),
            };
            let handler = self.handlers.policies[p].clone();
            let id_base = base.clone();
            let trigger = TriggerVal {
                key,
                route,
                ..trigger.clone()
            };
            // What it sends belongs to the flow of what it reacts to.
            let correlation: Rc<str> = delivery.cause.correlation_id.as_str().into();
            let within = span.clone();
            self.spawn(
                base,
                Some(serial),
                task,
                span,
                Box::new(move |rt: &Shared| {
                    let within = Within {
                        span: within.and_then(|span| span.active()),
                        host: None,
                        cause: None,
                        correlation: Some(correlation),
                    };
                    let cx = Effects::new(rt.clone(), Services::default(), &id_base, None, within);
                    handler(s, cx, trigger)
                }),
            );
        }
    }

    /// The span of a policy's reaction to one delivery for one key
    /// (upstream's `policyKit.run`, Kernel.ts): it continues the commit's trace.
    fn reaction_span(&self, policy: &Name, key: &str, delivery: &Delivery) -> Option<Rc<TaskSpan>> {
        if !self.telemetry.records() {
            return None;
        }
        let run = Run::Policy {
            policy: policy.clone(),
            committed: delivery.at,
        };
        let name = policy.clone();
        let key = key.to_string();
        let delivery = delivery.clone();
        TaskSpan::new(&self.telemetry, run, move |at| {
            let mut attributes = vec![
                (DomainAttribute::Policy.into(), name.as_str().into()),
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
}
