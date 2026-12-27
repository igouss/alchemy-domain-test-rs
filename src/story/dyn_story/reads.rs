use crate::block::Name;
use crate::dynamic::{EmissionVal, Key, StreamSpec};
use crate::message::short_type_name;
use crate::model::Services;
use crate::story::sealed::CheckOutcomeSealed;
use crate::story::{
    Check, CheckFn, ClientRead, ClientStep, EmittedExpect, ModelStep, QueryStep, ReadExpect,
    ReadStep, Step, StreamId, Unshared, ViewExpect, Violation,
};
use std::rc::Rc;

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn state_on(self, stream: StreamId, check: Check) -> Self {
        self.step(Step::Model(ModelStep::State { stream, check }))
    }

    pub(in crate::story) fn view_on(self, view: Key, key: &str, expect: ViewExpect) -> Self {
        self.step(Step::Model(ModelStep::View { view, key: key.to_string(), expect }))
    }

    pub(in crate::story) fn emitted_on(self, view: Key, key: &str, expected: Vec<Check>) -> Self {
        self.step(Step::Model(ModelStep::Emitted {
            view,
            key: key.to_string(),
            expect: EmittedExpect::Events(expected),
        }))
    }

    pub(in crate::story) fn emitted_is_on(
        self,
        view: Key,
        key: &str,
        holds: impl Fn(&[EmissionVal]) -> Result<(), Option<Violation>> + 'static,
    ) -> Self {
        self.step(Step::Model(ModelStep::Emitted {
            view,
            key: key.to_string(),
            expect: EmittedExpect::Holds(Rc::new(holds)),
        }))
    }

    pub(in crate::story) fn streamed_on(
        self,
        stream: StreamSpec,
        key: &str,
        expected: Vec<Check>,
    ) -> Self {
        self.step(Step::Model(ModelStep::Streamed { stream, key: key.to_string(), expected }))
    }

    pub(in crate::story) fn reading(
        self,
        read: ClientRead,
        key: &str,
        expect: ReadExpect,
        carried: Option<Services>,
    ) -> Self {
        self.step(Step::Model(ModelStep::Read(Rc::new(ReadStep {
            read,
            key: key.to_string(),
            expect,
            carried,
        }))))
    }

    pub(in crate::story) fn asking(self, step: QueryStep) -> Self {
        self.step(Step::Client(ClientStep::Query(Rc::new(step))))
    }

    pub(crate) fn resource<T: 'static>(self, holds: impl CheckFn<T>) -> Self {
        let resource = short_type_name::<T>();
        self.step(Step::Model(ModelStep::Resource {
            resource: Name::of_static(resource),
            check: Rc::new(move |resources| match resources.get::<T>() {
                None => Err(Unshared::NoHandler(resource)),
                Some(value) => match holds(&value).into_outcome() {
                    Ok(()) => Ok(()),
                    Err(None) => Err(Unshared::Fails(resource)),
                    Err(Some(why)) => Err(Unshared::Violated(resource, why)),
                },
            }),
        }))
    }
}
