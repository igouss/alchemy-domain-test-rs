use crate::Message;

/// A type a request carries as its context, such as the current actor
/// (upstream's `Domain.RequestContext`): `impl RequestContext for CurrentActor {}`.
/// A story, a host's caller and `Verify` provide it; a policy or a saga
/// provides it to the commands it sends. It is data, cloned into each
/// request that is sent with it, and a [`Message`], which a printed story
/// writes as code; an application's state that is not data (a handle, a pool)
/// is a [`Carrier`](crate::context::Carrier) of its contexts instead. See
/// [the context module's example](crate::context#examples).
pub trait RequestContext: Message {}
