use super::{AggregateList, Decision, DecisionStates, DecisionStep, Log, Reader, Reads, Slot};
use crate::block::Name;
use crate::dynamic::Val;
use crate::verify::{RuleId, RuleKind, StepViolation};
use crate::{Aggregate, Block, Command, Cx, Envelope};
use std::marker::PhantomData;

impl<A: Aggregate> Reads for Slot<A> {
    type Keys = String;
    type States = A::State;

    fn aggregates(list: &mut AggregateList) {
        list.add::<A>();
    }
    fn read(id: String, reader: &mut Reader<'_>) -> Self {
        reader.slot(id)
    }

    fn check_invariants(state: &A::State) -> Result<(), StepViolation> {
        crate::verify::check_invariants::<A>(state)
    }

    fn build_step(
        id: String,
        state: &A::State,
        log: &Log,
        next_read: &mut usize,
        slots_meta: &mut Vec<(Name, String)>,
    ) -> Self {
        let read = *next_read;
        *next_read += 1;
        slots_meta.push((Name::of_static(A::NAME), id.clone()));
        Slot {
            id,
            state: state.clone(),
            version: 0,
            read,
            log: log.clone(),
            aggregate: PhantomData,
        }
    }

    fn fold_step(
        before: &Self,
        events: &[(usize, Val)],
        slots_meta: &[(Name, String)],
        now: crate::Timestamp,
        command_id: &str,
    ) -> Result<(Self, A::State), StepViolation> {
        let stream = format!("{}/{}", A::NAME, before.id);
        let my_agg = Name::of_static(A::NAME);
        let mut after = before.state.clone();
        let mut seq = before.version;
        for (slot_idx, val) in events {
            let Some((agg, id)) = slots_meta.get(*slot_idx) else {
                continue;
            };
            if *agg != my_agg || id != &before.id {
                continue;
            }
            if let Some(event) = val.downcast_ref::<A::Event>() {
                if let Some(subject) = crate::Message::unsealed(event) {
                    return Err(StepViolation::new(
                        RuleId::new(A::NAME, "Unsealed"),
                        RuleKind::Settles,
                        format!(
                            "event {} holds a value for {subject} that was never sealed",
                            crate::Message::tag(event)
                        ),
                        None,
                    ));
                }
                seq = seq.saturating_add(1);
                let envelope = Envelope::new(&before.id, &stream, seq, now, command_id, command_id);
                after = A::evolve(after, event, &envelope);
            }
        }
        crate::verify::check_invariants::<A>(&after)?;
        let slot = Slot {
            id: before.id.clone(),
            state: after.clone(),
            version: seq,
            read: before.read,
            log: Log::default(),
            aggregate: PhantomData,
        };
        Ok((slot, after))
    }
}

impl<A: Aggregate> Reads for Vec<Slot<A>> {
    type Keys = Vec<String>;
    type States = Vec<A::State>;

    fn aggregates(list: &mut AggregateList) {
        list.add::<A>();
    }
    fn read(ids: Vec<String>, reader: &mut Reader<'_>) -> Self {
        ids.into_iter().map(|id| reader.slot(id)).collect()
    }

    fn check_invariants(states: &Vec<A::State>) -> Result<(), StepViolation> {
        for state in states {
            crate::verify::check_invariants::<A>(state)?;
        }
        Ok(())
    }

    fn build_step(
        ids: Vec<String>,
        states: &Vec<A::State>,
        log: &Log,
        next_read: &mut usize,
        slots_meta: &mut Vec<(Name, String)>,
    ) -> Self {
        ids.into_iter()
            .enumerate()
            .map(|(i, id)| {
                let state = states.get(i).cloned().unwrap_or_default();
                <Slot<A> as Reads>::build_step(id, &state, log, next_read, slots_meta)
            })
            .collect()
    }

    fn fold_step(
        before: &Self,
        events: &[(usize, Val)],
        slots_meta: &[(Name, String)],
        now: crate::Timestamp,
        command_id: &str,
    ) -> Result<(Self, Vec<A::State>), StepViolation> {
        let mut slots = Vec::with_capacity(before.len());
        let mut states = Vec::with_capacity(before.len());
        for slot in before {
            let (after_slot, after_state) =
                <Slot<A> as Reads>::fold_step(slot, events, slots_meta, now, command_id)?;
            slots.push(after_slot);
            states.push(after_state);
        }
        Ok((slots, states))
    }
}

macro_rules! tuple_reads {
    ($($r:ident $k:ident $s:ident $b:ident $a:ident $as:ident),+) => {
        impl<$($r: Reads),+> Reads for ($($r,)+) {
            type Keys = ($($r::Keys,)+);
            type States = ($($r::States,)+);

            fn aggregates(list: &mut AggregateList) {
                $($r::aggregates(list);)+
            }
            fn read(($($k,)+): Self::Keys, reader: &mut Reader<'_>) -> Self {
                ($($r::read($k, reader),)+)
            }
            fn check_invariants(($($s,)+): &Self::States) -> Result<(), StepViolation> {
                $($r::check_invariants($s)?;)+
                Ok(())
            }
            fn build_step(
                ($($k,)+): Self::Keys,
                ($($s,)+): &Self::States,
                log: &Log,
                next_read: &mut usize,
                slots_meta: &mut Vec<(Name, String)>,
            ) -> Self {
                ($($r::build_step($k, $s, log, next_read, slots_meta),)+)
            }
            fn fold_step(
                ($($b,)+): &Self,
                events: &[(usize, Val)],
                slots_meta: &[(Name, String)],
                now: crate::Timestamp,
                command_id: &str,
            ) -> Result<(Self, Self::States), StepViolation> {
                $(let ($a, $as) = $r::fold_step($b, events, slots_meta, now, command_id)?;)+
                Ok((($($a,)+), ($($as,)+)))
            }
        }
    };
}

tuple_reads!(R1 k1 s1 b1 a1 as1, R2 k2 s2 b2 a2 as2);
tuple_reads!(R1 k1 s1 b1 a1 as1, R2 k2 s2 b2 a2 as2, R3 k3 s3 b3 a3 as3);
tuple_reads!(R1 k1 s1 b1 a1 as1, R2 k2 s2 b2 a2 as2, R3 k3 s3 b3 a3 as3, R4 k4 s4 b4 a4 as4);
tuple_reads!(
    R1 k1 s1 b1 a1 as1,
    R2 k2 s2 b2 a2 as2,
    R3 k3 s3 b3 a3 as3,
    R4 k4 s4 b4 a4 as4,
    R5 k5 s5 b5 a5 as5
);
tuple_reads!(
    R1 k1 s1 b1 a1 as1,
    R2 k2 s2 b2 a2 as2,
    R3 k3 s3 b3 a3 as3,
    R4 k4 s4 b4 a4 as4,
    R5 k5 s5 b5 a5 as5,
    R6 k6 s6 b6 a6 as6
);

/// Check every aggregate's invariants on the starting states of a [`Decision`].
pub(crate) fn check_decision_invariants_inner<D: Decision>(
    states: &DecisionStates<D>,
) -> Result<(), StepViolation> {
    D::Reads::check_invariants(states)
}

/// Pure single-step check for a [`Decision`], backing
/// [`crate::verify::check_decision_step`].
pub(crate) fn check_decision_step_inner<D: Decision>(
    states: &DecisionStates<D>,
    command: &D::Command,
    cx: &Cx<'_, <D::Command as Command>::Context>,
) -> Result<Option<DecisionStates<D>>, StepViolation> {
    let keys = D::reads(command);
    let log = Log::default();
    let mut next_read = 0usize;
    let mut slots_meta = Vec::new();
    let mut slots =
        D::Reads::build_step(keys.clone(), states, &log, &mut next_read, &mut slots_meta);
    let Ok(()) = D::decide(&mut slots, command, cx) else {
        return Ok(None);
    };
    let recorded = log.borrow();
    let before = {
        let mut nr = 0usize;
        let mut sm = Vec::new();
        D::Reads::build_step(keys, states, &Log::default(), &mut nr, &mut sm)
    };
    let story = |outcome: &str| {
        format!(
            "Story::new()\n    .clock(\"{}\")\n    // from {states:?}\n    .when({})\n    // {outcome}",
            cx.now(),
            crate::message::value::code(command),
        )
    };
    let (after, after_states) =
        match D::Reads::fold_step(&before, &recorded, &slots_meta, cx.now(), cx.command_id()) {
            Ok(pair) => pair,
            Err(violation) => return Err(violation.with_story(story("broke aggregate rule"))),
        };
    if !recorded.is_empty() {
        let events: Vec<Val> = recorded.iter().map(|(_, val)| val.clone()).collect();
        let step = DecisionStep {
            before: &before,
            after: &after,
            command,
            events: &events,
            services: cx.services,
        };
        let decision_name = <D::Command as Block>::NAME;
        for rule in D::transitions() {
            if !(rule.holds)(&step) {
                let outcome = format!("-> {after_states:?}");
                return Err(StepViolation::new(
                    RuleId::new(decision_name, rule.name),
                    RuleKind::DecisionTransition,
                    format!(
                        "{} went from {states:?} to {after_states:?}",
                        crate::message::value::code(command),
                    ),
                    Some(story(&outcome)),
                ));
            }
        }
    }
    Ok(Some(after_states))
}
