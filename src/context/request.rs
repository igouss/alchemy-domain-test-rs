use std::fmt;

/// A type a request carries as its context, such as the current actor
/// (upstream's `Domain.RequestContext`): `impl RequestContext for CurrentActor {}`.
/// A story, a host's caller and `Verify` provide it; a policy or a saga
/// provides it to the commands it sends. It is a value, cloned into each
/// request that is sent with it. See [the context module's example](crate::context#examples).
pub trait RequestContext: Clone + fmt::Debug + 'static {}
