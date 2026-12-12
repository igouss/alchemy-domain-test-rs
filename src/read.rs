//! Who reads a view or a stream (upstream's Read.ts). A view or a stream
//! declares the request contexts a client's read of it is sent with and
//! what refuses one (`#[view(context = .., rejection = ..)]`); one that
//! declares either guards its reads, and a model takes it with its
//! validator, which judges each read through a [`Host`](crate::host::Host)
//! from who reads, the key, and the key's state ([`ValidatesView`]) or its
//! latest entry ([`ValidatesStream`]). A read from inside the model (a
//! policy's, a query's, a rule's, a story step's) is not judged, as
//! upstream judges only a client's read through an Api.
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::read::{ReadRequest, ValidatesView};
//! # use bank_domain::*;
//! /// Owners and agents read a summary.
//! struct MustOwn;
//!
//! impl ValidatesView<AccountSummary> for MustOwn {
//!     fn validate(
//!         &self,
//!         read: &ReadRequest<'_, CurrentActor>,
//!         summary: Option<&Summary>,
//!     ) -> Result<(), NotOwner> {
//!         must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
//!     }
//! }
//! ```

pub use crate::dynamic::{ReadMode, ReadRequest};

use crate::context::{Context, read_without};
use crate::dynamic::{EntryVal, ReadGuard, Val, Validate};
use crate::message::{Defect, Exit, Never, typed};
use crate::model::Services;
use crate::projection::{Entry, Stream, entries_of};
use crate::resources::Resources;
use crate::view::View;
use std::any::TypeId;
use std::rc::Rc;

/// A model's validator of the view `V`'s reads (upstream's
/// `V.toLayer(validate)`), which each run builds afresh over its
/// [`Resources`]: it lets a client's read of a key through, or refuses it.
pub trait ValidatesView<V: View>: 'static {
    /// Judge a read from who reads (`read.context()`), how (`read.mode()`),
    /// the key, and its state: `None` for a key no event reached.
    ///
    /// # Errors
    /// The view's rejection of the reader.
    fn validate(
        &self,
        read: &ReadRequest<'_, V::Context>,
        state: Option<&V::State>,
    ) -> Result<(), V::Rejection>;
}

/// A model's validator of the stream `St`'s reads, as [`ValidatesView`] is
/// a view's, judged on the key's latest entry.
pub trait ValidatesStream<St: Stream>: 'static {
    /// Judge a read from who reads, how, the key, and its latest entry:
    /// `None` for a key with none.
    ///
    /// # Errors
    /// The stream's rejection of the reader.
    fn validate(
        &self,
        read: &ReadRequest<'_, St::Context>,
        latest: Option<&Entry<St>>,
    ) -> Result<(), St::Rejection>;
}

/// The guard the view `V` declares, with the validator each run builds
/// with `make`, lowered.
pub(crate) fn view_guard<V: View, H: ValidatesView<V>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> ReadGuard<Val> {
    declared::<V::Context, V::Rejection, Val>().validator(move |resources| {
        let handler = make(resources);
        let validate: Validate<Val> = Rc::new(move |request, state, services| {
            Ok(judged::<V::Context>(V::NAME, request, services, |read| {
                let state = (state.map(|state| typed::<V::State>(state, "a state")).transpose())
                    .map_err(|fault| Defect::new(fault.to_string()))?;
                Ok(handler.validate(read, state).map_err(Val::new))
            }))
        });
        Ok(validate)
    })
}

/// The guard the stream `St` declares, with the validator each run builds
/// with `make`, lowered.
pub(crate) fn stream_guard<St: Stream, H: ValidatesStream<St>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> ReadGuard<EntryVal> {
    declared::<St::Context, St::Rejection, EntryVal>().validator(move |resources| {
        let handler = make(resources);
        let validate: Validate<EntryVal> = Rc::new(move |request, latest, services| {
            Ok(judged::<St::Context>(St::NAME, request, services, |read| {
                let latest = match latest {
                    None => None,
                    Some(entry) => Some(
                        entries_of::<St>(std::slice::from_ref(entry)).pop().ok_or_else(|| {
                            Defect::new(format!("{}'s latest entry is of another type", St::NAME))
                        })?,
                    ),
                };
                Ok(handler.validate(read, latest.as_ref()).map_err(Val::new))
            }))
        });
        Ok(validate)
    })
}

/// What a typed view or stream declares: the request contexts `X`, and
/// rejections unless `R` is [`Never`].
fn declared<X: Context, R: 'static, S>() -> ReadGuard<S> {
    let guard = X::declared().into_iter().fold(ReadGuard::new(), ReadGuard::context);
    if TypeId::of::<R>() == TypeId::of::<Never>() { guard } else { guard.rejects() }
}

/// How a typed validator judges a read of the view or the stream `name`
/// sent with `services`: `judge` decides it over the read with its
/// contexts `X`, or dies.
fn judged<X: Context>(
    name: &str,
    request: &ReadRequest<'_>,
    services: &Services,
    judge: impl FnOnce(&ReadRequest<'_, X>) -> Result<Result<(), Val>, Defect>,
) -> Exit<(), Val> {
    let context = match X::read(services) {
        Ok(context) => context,
        Err(missing) => return Exit::Die(read_without(name, &missing)),
    };
    match judge(&ReadRequest { mode: request.mode, key: request.key, context }) {
        Ok(Ok(())) => Exit::Success(()),
        Ok(Err(rejection)) => Exit::Failure(rejection),
        Err(defect) => Exit::Die(defect),
    }
}
