//! Transport-agnostic JSON wire driver ([`WireDriver`] and [`WireTransport`]).
//!
//! Bridges any external or sandboxed implementation (a `.wasm` module via
//! Wasmtime, a child process over stdio, an HTTP service) directly to
//! [`Driver`](super::Driver) without per-command or per-query boilerplate.

use super::DriverFuture;
use super::sealed::Drives;
use crate::context::{Context, ContextKey, asked_without, sent_without};
use crate::dynamic::{Key, Val};
use crate::message::typed;
use crate::model::Services;
use crate::query::{PageOptions, Query};
use crate::{Command, Defect, Exit, RequestContext, Timestamp};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::convert::Infallible;
use std::fmt;
use std::future::Future;
use std::time::Duration;

/// A byte-oriented request/response transport behind [`WireDriver`].
///
/// Each run of a story or [`Verify::driver`](crate::Verify::driver) calls
/// [`start`](Self::start) to obtain a fresh, isolated session (for example, a
/// fresh WebAssembly instance or child process), then sends UTF-8 JSON
/// requests through [`call`](Self::call) and reads UTF-8 JSON responses back.
pub trait WireTransport: Sized + 'static {
    /// Configuration shared across every run (such as a precompiled WASM
    /// module or a subprocess command).
    type Config: 'static;

    /// Start a fresh, isolated transport session from `config`.
    ///
    /// # Errors
    /// Returns a [`Defect`] if the session cannot be started.
    fn start(config: &Self::Config) -> impl Future<Output = Result<Self, Defect>>;

    /// Send one UTF-8 JSON request frame and await one UTF-8 JSON response frame.
    ///
    /// # Errors
    /// Returns a [`Defect`] if the transport traps, disconnects, or fails I/O.
    fn call(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>>;
}

/// Request contexts that [`WireDriver`] can read from [`Services`] and serialize
/// onto the wire.
///
/// Implemented for `()` (no context), any [`RequestContext`] that implements
/// [`Serialize`], and tuples of up to four of them.
pub trait WireContext: Context {
    /// Read the declared context from `services` and encode it as JSON,
    /// returning `Ok(None)` for `()`.
    ///
    /// # Errors
    /// Returns the missing [`ContextKey`] if a declared context was not provided,
    /// or a [`Defect`] if serialization fails.
    fn encode_from(services: &Services) -> Result<Option<Value>, ContextEncodeError>;
}

/// Why reading or serializing a request context for the wire failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextEncodeError {
    /// A declared request context was not present in [`Services`].
    Missing(ContextKey),
    /// Serializing the context to JSON failed.
    Encode(Defect),
}

impl fmt::Display for ContextEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContextEncodeError::Missing(key) => key.fmt(f),
            ContextEncodeError::Encode(defect) => defect.fmt(f),
        }
    }
}

impl std::error::Error for ContextEncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ContextEncodeError::Missing(key) => Some(key),
            ContextEncodeError::Encode(defect) => Some(defect),
        }
    }
}

impl WireContext for () {
    fn encode_from(_: &Services) -> Result<Option<Value>, ContextEncodeError> {
        Ok(None)
    }
}

impl<T: RequestContext + Serialize> WireContext for T {
    fn encode_from(services: &Services) -> Result<Option<Value>, ContextEncodeError> {
        let value = services
            .get::<T>()
            .ok_or_else(|| ContextEncodeError::Missing(ContextKey::of::<T>()))?;
        serde_json::to_value(value).map(Some).map_err(|err| {
            ContextEncodeError::Encode(Defect::new(format!("encode context: {err}")))
        })
    }
}

macro_rules! wire_tuple_context {
    ($($t:ident),+) => {
        impl<$($t: RequestContext + Serialize),+> WireContext for ($($t,)+) {
            fn encode_from(services: &Services) -> Result<Option<Value>, ContextEncodeError> {
                let mut items = Vec::new();
                $(
                    let item = services
                        .get::<$t>()
                        .ok_or_else(|| ContextEncodeError::Missing(ContextKey::of::<$t>()))?;
                    let encoded = serde_json::to_value(item).map_err(|err| {
                        ContextEncodeError::Encode(Defect::new(format!("encode context: {err}")))
                    })?;
                    items.push(encoded);
                )+
                Ok(Some(Value::Array(items)))
            }
        }
    };
}

wire_tuple_context!(A, B);
wire_tuple_context!(A, B, C);
wire_tuple_context!(A, B, C, D);

/// Marker for [`WireRejection`] when a rejection type implements [`DeserializeOwned`].
#[derive(Debug)]
pub enum FromJson {}

/// Marker for [`WireRejection`] when a command or query never rejects ([`Infallible`]).
#[derive(Debug)]
pub enum NoRejection {}

/// Decodes a command or query rejection from a wire JSON value.
///
/// Implemented for every `T: DeserializeOwned` (via [`FromJson`]) and for
/// [`Infallible`] (via [`NoRejection`], treating any wire rejection as a defect).
pub trait WireRejection<Marker>: crate::Message {
    /// Decode `value` as a rejection for `op`, or return a [`Defect`].
    ///
    /// # Errors
    /// Returns a [`Defect`] if the rejection cannot be decoded or was unexpected.
    fn decode_wire(op: &str, value: Value) -> Result<Val, Defect>;
}

impl<T: crate::Message + DeserializeOwned> WireRejection<FromJson> for T {
    fn decode_wire(op: &str, value: Value) -> Result<Val, Defect> {
        serde_json::from_value::<T>(value)
            .map(Val::new)
            .map_err(|err| Defect::new(format!("decode rejection payload for {op}: {err}")))
    }
}

impl WireRejection<NoRejection> for Infallible {
    fn decode_wire(op: &str, value: Value) -> Result<Val, Defect> {
        Err(Defect::new(format!("unexpected rejection for {op}: {value}")))
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum WireRequest<'a> {
    Command {
        name: &'static str,
        payload: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        context: Option<Value>,
    },
    Query {
        name: &'static str,
        input: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<&'a PageOptions>,
        #[serde(skip_serializing_if = "Option::is_none")]
        context: Option<Value>,
    },
    SetClock {
        at: Timestamp,
        millis: i64,
    },
    Advance {
        millis: u64,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WireStatus {
    Ok,
    Rejected,
    Defect,
}

#[derive(Deserialize)]
struct RawWireResponse {
    status: WireStatus,
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize)]
#[serde(from = "RawWireResponse")]
enum WireResponse {
    Ok(Value),
    Rejected(Value),
    Defect(String),
}

impl From<RawWireResponse> for WireResponse {
    fn from(raw: RawWireResponse) -> Self {
        match raw.status {
            WireStatus::Ok => Self::Ok(raw.value),
            WireStatus::Rejected => Self::Rejected(raw.value),
            WireStatus::Defect => Self::Defect(match raw.value {
                Value::String(message) => message,
                other => other.to_string(),
            }),
        }
    }
}

async fn exchange<T: WireTransport>(
    transport: &mut T,
    request: &WireRequest<'_>,
) -> Result<WireResponse, Defect> {
    let bytes = serde_json::to_vec(request)
        .map_err(|err| Defect::new(format!("encode wire request: {err}")))?;
    let response = transport.call(&bytes).await?;
    serde_json::from_slice(&response)
        .map_err(|err| Defect::new(format!("decode wire response: {err}")))
}

async fn call_erased<T, OkVal, ErrVal, M>(
    transport: &mut T,
    op: &str,
    request: &WireRequest<'_>,
) -> Exit<Val, Val>
where
    T: WireTransport,
    OkVal: crate::Message + DeserializeOwned,
    ErrVal: WireRejection<M>,
{
    match exchange(transport, request).await {
        Err(defect) => Exit::Die(defect),
        Ok(WireResponse::Defect(message)) => Exit::Die(Defect::new(message)),
        Ok(WireResponse::Ok(value)) => match serde_json::from_value::<OkVal>(value) {
            Ok(decoded) => Exit::Success(Val::new(decoded)),
            Err(err) => Exit::Die(Defect::new(format!("decode ok payload for {op}: {err}"))),
        },
        Ok(WireResponse::Rejected(value)) => match ErrVal::decode_wire(op, value) {
            Ok(decoded) => Exit::Failure(decoded),
            Err(defect) => Exit::Die(defect),
        },
    }
}

type SendFn<T> = for<'a> fn(&'a mut T, &'a Val, &'a Services) -> DriverFuture<'a, Exit<Val, Val>>;
type AskFn<T> = for<'a> fn(
    &'a mut T,
    &'a Val,
    &'a PageOptions,
    &'a Services,
) -> DriverFuture<'a, Exit<Val, Val>>;

struct RegisteredCommand<T> {
    declares: fn() -> Vec<ContextKey>,
    send: SendFn<T>,
}

/// A [`Driver`](super::Driver) backed by a [`WireTransport`], dispatching
/// registered commands and queries over the JSON wire protocol.
///
/// Register the commands and queries the remote system handles with
/// [`command`](Self::command), [`infallible_command`](Self::infallible_command),
/// and [`query`](Self::query), then pass `&driver` to
/// [`Story::check_on`](crate::Story::check_on) or
/// [`Verify::driver`](crate::Verify::driver).
pub struct WireDriver<T: WireTransport> {
    config: T::Config,
    commands: HashMap<Key, RegisteredCommand<T>>,
    queries: HashMap<Key, AskFn<T>>,
}

impl<T: WireTransport> fmt::Debug for WireDriver<T>
where
    T::Config: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireDriver")
            .field("config", &self.config)
            .field("commands", &self.commands.len())
            .field("queries", &self.queries.len())
            .finish()
    }
}

impl<T: WireTransport> WireDriver<T> {
    /// Create a wire driver from `config`, starting a fresh transport session
    /// for each story or verification run.
    #[must_use]
    pub fn new(config: T::Config) -> Self {
        Self { config, commands: HashMap::new(), queries: HashMap::new() }
    }

    /// Register a command `C` whose rejection deserializes from JSON.
    #[must_use]
    pub fn command<C>(self) -> Self
    where
        C: Command + Serialize,
        C::Reply: DeserializeOwned,
        C::Rejection: DeserializeOwned,
        C::Context: WireContext,
    {
        self.register_command::<C, FromJson>()
    }

    /// Register a command `C` that never rejects (`Rejection = Infallible`).
    #[must_use]
    pub fn infallible_command<C>(self) -> Self
    where
        C: Command<Rejection = Infallible> + Serialize,
        C::Reply: DeserializeOwned,
        C::Context: WireContext,
    {
        self.register_command::<C, NoRejection>()
    }

    fn register_command<C, M>(mut self) -> Self
    where
        C: Command + Serialize,
        C::Reply: DeserializeOwned,
        C::Rejection: WireRejection<M>,
        C::Context: WireContext,
    {
        fn send_impl<'a, T, C, M>(
            transport: &'a mut T,
            value: &'a Val,
            services: &'a Services,
        ) -> DriverFuture<'a, Exit<Val, Val>>
        where
            T: WireTransport,
            C: Command + Serialize,
            C::Reply: DeserializeOwned,
            C::Rejection: WireRejection<M>,
            C::Context: WireContext,
        {
            Box::pin(async move {
                let command = match typed::<C>(value, "command") {
                    Ok(command) => command,
                    Err(fault) => return Exit::Die(Defect::new(fault.to_string())),
                };
                let context = match C::Context::encode_from(services) {
                    Ok(context) => context,
                    Err(ContextEncodeError::Missing(key)) => {
                        return Exit::Die(sent_without(C::NAME, &key));
                    }
                    Err(ContextEncodeError::Encode(defect)) => return Exit::Die(defect),
                };
                let payload = match serde_json::to_value(command) {
                    Ok(payload) => payload,
                    Err(err) => {
                        return Exit::Die(Defect::new(format!(
                            "encode command {}: {err}",
                            C::NAME
                        )));
                    }
                };
                let request = WireRequest::Command { name: C::NAME, payload, context };
                call_erased::<T, C::Reply, C::Rejection, M>(transport, C::NAME, &request).await
            })
        }

        self.commands.insert(
            Key::of::<C>(),
            RegisteredCommand {
                declares: <C::Context as Context>::declared,
                send: send_impl::<T, C, M>,
            },
        );
        self
    }

    /// Register a query `Q` (unpaged or paged, fallible or infallible).
    #[must_use]
    pub fn query<Q, M>(mut self, _: Q) -> Self
    where
        Q: Query,
        Q::Input: Serialize,
        Q::Output: DeserializeOwned,
        Q::Rejection: WireRejection<M>,
        Q::Context: WireContext,
    {
        fn ask_impl<'a, T, Q, M>(
            transport: &'a mut T,
            input: &'a Val,
            page: &'a PageOptions,
            services: &'a Services,
        ) -> DriverFuture<'a, Exit<Val, Val>>
        where
            T: WireTransport,
            Q: Query,
            Q::Input: Serialize,
            Q::Output: DeserializeOwned,
            Q::Rejection: WireRejection<M>,
            Q::Context: WireContext,
        {
            Box::pin(async move {
                let input = match typed::<Q::Input>(input, "query input") {
                    Ok(input) => input,
                    Err(fault) => return Exit::Die(Defect::new(fault.to_string())),
                };
                let context = match Q::Context::encode_from(services) {
                    Ok(context) => context,
                    Err(ContextEncodeError::Missing(key)) => {
                        return Exit::Die(asked_without(Q::NAME, &key));
                    }
                    Err(ContextEncodeError::Encode(defect)) => return Exit::Die(defect),
                };
                let input = match serde_json::to_value(input) {
                    Ok(input) => input,
                    Err(err) => {
                        return Exit::Die(Defect::new(format!("encode query {}: {err}", Q::NAME)));
                    }
                };
                let page = (page.after.is_some() || page.take.is_some()).then_some(page);
                let request = WireRequest::Query { name: Q::NAME, input, page, context };
                call_erased::<T, Q::Output, Q::Rejection, M>(transport, Q::NAME, &request).await
            })
        }

        self.queries.insert(Key::query::<Q>(), ask_impl::<T, Q, M>);
        self
    }
}

impl<T: WireTransport> Drives for WireDriver<T> {
    type Session = T;

    fn start(&self) -> DriverFuture<'_, Result<T, Defect>> {
        Box::pin(T::start(&self.config))
    }

    fn send<'a>(
        &'a self,
        session: &'a mut T,
        command: &'a Key,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        match self.commands.get(command) {
            Some(entry) => (entry.send)(session, value, services),
            None => Box::pin(std::future::ready(Exit::Die(Defect::new(format!(
                "the wire driver does not take command {}",
                command.name()
            ))))),
        }
    }

    fn query<'a>(
        &'a self,
        session: &'a mut T,
        query: &'a Key,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        match self.queries.get(query) {
            Some(ask) => ask(session, input, page, services),
            None => Box::pin(std::future::ready(Exit::Die(Defect::new(format!(
                "the wire driver does not answer query {}",
                query.name()
            ))))),
        }
    }

    fn declares(&self, command: &Key) -> Vec<ContextKey> {
        self.commands.get(command).map_or_else(Vec::new, |entry| (entry.declares)())
    }

    fn set_clock<'a>(
        &'a self,
        session: &'a mut T,
        at: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            exchange_ok(session, "set_clock", &WireRequest::SetClock { at, millis: at.millis() })
                .await
        })
    }

    fn advance<'a>(
        &'a self,
        session: &'a mut T,
        by: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            let millis = u64::try_from(by.as_millis())
                .map_err(|_| Defect::new("advance duration overflows u64 milliseconds"))?;
            exchange_ok(session, "advance", &WireRequest::Advance { millis }).await
        })
    }
}

async fn exchange_ok<T: WireTransport>(
    session: &mut T,
    op: &str,
    request: &WireRequest<'_>,
) -> Result<(), Defect> {
    match exchange(session, request).await? {
        WireResponse::Ok(_) => Ok(()),
        WireResponse::Defect(message) => Err(Defect::new(message)),
        WireResponse::Rejected(value) => {
            Err(Defect::new(format!("unexpected rejection for {op}: {value}")))
        }
    }
}

#[cfg(test)]
mod tests;
