#[cfg(feature = "wasm")]
mod binding;
mod calls;
mod commands;
mod sagas;

pub(crate) use sagas::ActiveRun;

use crate::Timestamp;
use crate::block::StreamRef;
use crate::dynamic::{Key, Val};
use crate::model::{ModelDef, NotInModel, Services};
use crate::rewrite::{
    CompactReceipt, CompactionLossy, InvariantBroken, RewriteOptions, RewriteReceipt,
};
use crate::vault::{Seal, Sealed, SubjectShredded};
use crate::{Defect, Message};
use std::cell::Cell;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;

use super::{Handling, Inner, Note, Resource, RewriteFailure, RewriteRun, SendMeta, Shared};
use crate::telemetry::{self, ActiveSpan, AttributeKey, AttributeValue, SpanContext};

/// Return `Pending` once, saying why; merged with what other branches of the
/// task said in the same poll.
pub(super) async fn pause(rt: &Shared, note: Note) {
    let mut note = Some(note);
    poll_fn(|_| match note.take() {
        Some(note) => {
            rt.note(note);
            Poll::Pending
        }
        None => Poll::Ready(()),
    })
    .await;
}

/// Hold the running task's turn while its host works: see [`Note::Busy`].
pub(crate) async fn hold_turn(rt: &Shared) {
    pause(rt, Note::Busy).await;
}

pub(crate) async fn die<T>(rt: &Shared, defect: impl Into<Defect>) -> T {
    let defect = defect.into();
    loop {
        pause(rt, Note::Died(defect.clone())).await;
    }
}

/// End the task interrupted: a saga run ends
/// [`SagaStatus::Interrupted`](crate::saga::SagaStatus::Interrupted), and any
/// other task fails as one.
pub(crate) async fn interrupt<T>(rt: &Shared) -> T {
    loop {
        pause(rt, Note::Interrupted).await;
    }
}

/// Which task kind owns an [`Effects`] handle: either a policy reaction or a saga run.
#[derive(Clone)]
pub(crate) enum EffectsOwner {
    Policy {
        /// A policy's delivery, followed to deliver it again.
        handling: Option<Rc<Handling>>,
    },
    Saga {
        run: Rc<ActiveRun>,
        /// The span that started the saga run, which the run's span links to.
        cause: Option<SpanContext>,
    },
}

impl EffectsOwner {
    pub(crate) fn cause(&self) -> Option<&SpanContext> {
        match self {
            EffectsOwner::Saga { cause, .. } => cause.as_ref(),
            EffectsOwner::Policy { .. } => None,
        }
    }
}

/// What a policy or a saga acts through. Cheap to clone. See
/// [`Policy`'s example](trait@crate::Policy#examples).
///
/// # Panics
/// They act only inside the run of the policy or saga the model handed them
/// to: kept after it (in a run's shared state, say) and awaited elsewhere, a
/// method that waits on the model (a saga's step, a call, a wait) panics.
#[derive(Clone)]
pub struct Effects {
    pub(super) rt: Shared,
    pub(super) services: Services,
    pub(super) id_base: Rc<str>,
    pub(super) sent: Rc<Cell<u32>>,
    pub(super) owner: EffectsOwner,
    pub(super) within: Within,
}

impl std::fmt::Debug for Effects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Effects").field("id_base", &self.id_base).finish_non_exhaustive()
    }
}

/// The span a policy's reaction or a saga run acts in (when a tracer
/// records it), and the flow it belongs to: what it sends continues the one
/// and keeps the other.
#[derive(Clone, Default)]
pub(crate) struct Within {
    pub span: Option<ActiveSpan>,
    /// A span the host opened inside `span` around what it asks for now
    /// ([`Effects::in_span`]): what is started from here continues it instead.
    pub host: Option<SpanContext>,
    /// The correlation id of what it reacts to, or of the run; `None`: each
    /// command it sends starts a flow of its own.
    pub correlation: Option<Rc<str>>,
}

impl Effects {
    pub(crate) fn new(
        rt: Shared,
        services: Services,
        id_base: Rc<str>,
        owner: EffectsOwner,
        within: Within,
    ) -> Self {
        let sent = Rc::new(Cell::new(0));
        Effects { rt, services, id_base, sent, owner, within }
    }

    /// Annotate the span the policy's reaction or the saga run runs in
    /// (upstream's `annotateCurrentSpan`): set `key` to `value`, replacing
    /// what the key held. Nothing is recorded, and `value` is never read,
    /// unless a tracer records the span.
    pub fn annotate(&self, key: impl Into<AttributeKey>, value: impl Into<AttributeValue>) {
        telemetry::annotate(self.within.span.as_ref(), key, value);
    }

    /// The span the policy's reaction or the saga run runs in, when a tracer
    /// records it.
    #[must_use]
    pub fn span(&self) -> Option<&SpanContext> {
        self.within.span.as_ref().map(ActiveSpan::context)
    }

    /// The span what it starts now continues (or a saga run it starts links
    /// to): the host's span it acts in, else the policy's or the run's.
    pub(super) fn parent(&self) -> Option<&SpanContext> {
        self.within.host.as_ref().or_else(|| self.span())
    }

    /// These effects, acting in a span the host opened inside the one the
    /// policy's reaction or the saga run runs in (a host language's own
    /// span around a send, say): what they send, schedule, unschedule, call,
    /// rewrite or compact is that span's child, and a saga run they start
    /// links to it. The tracer the story records with minted `span`; the
    /// runtime only passes it on. Annotations still go to the runtime's span.
    #[must_use]
    pub fn in_span(&self, span: SpanContext) -> Effects {
        let mut effects = self.clone();
        effects.within.host = Some(span);
        effects
    }

    /// The flow what it sends belongs to: the one it acts in, or the command's own.
    pub(super) fn correlation(&self, command_id: &str) -> Rc<str> {
        self.within.correlation.clone().unwrap_or_else(|| command_id.into())
    }

    fn meta(&self, command_id: impl Into<Rc<str>>) -> SendMeta {
        SendMeta::new(command_id, self.within.correlation.clone(), self.parent().cloned())
    }

    pub(crate) fn runtime(&self) -> &Shared {
        &self.rt
    }

    pub(crate) fn model(&self) -> &ModelDef {
        &self.rt.setup.model
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.rt.now()
    }

    pub(crate) fn services(&self) -> &Services {
        &self.services
    }

    /// These effects, giving these services to the commands sent through them.
    pub(crate) fn serving(&self, services: Services) -> Effects {
        Effects { services, ..self.clone() }
    }

    /// In a saga, a step of its own that a story can order among the
    /// others, named `what`; a policy's delivery is one turn, sends and all.
    pub(crate) async fn step(&self, what: impl FnOnce() -> String) {
        if matches!(self.owner, EffectsOwner::Saga { .. }) {
            pause(&self.rt, Note::Yielded(what().into())).await;
        }
    }

    /// The id of the next command or rewrite sent through these effects.
    fn next_id(&self) -> String {
        self.sent.set(self.sent.get() + 1);
        format!("{}:{}", self.id_base, self.sent.get())
    }

    /// Shred a subject's key in the story's vault (upstream's `vault.shred`):
    /// nothing sealed for them opens afterwards, nothing new is sealed for
    /// them, and no stored event changes.
    pub async fn shred(&self, subject: &str) {
        self.step(|| format!("shred {subject}")).await;
        self.rt.write_access_with(|| Resource::Subject(subject.into()));
        self.rt.state_mut().vault.shred(subject);
    }

    /// Shred a subject's key and allow sealing for them again under a new key
    /// generation (upstream's `vault.shred(subject, { reuse: true })`): what
    /// was sealed before stays unreadable.
    pub async fn shred_for_reuse(&self, subject: &str) {
        self.step(|| format!("shred {subject}")).await;
        self.rt.write_access_with(|| Resource::Subject(subject.into()));
        self.rt.state_mut().vault.shred_for_reuse(subject);
    }

    /// The value inside a sealed one (upstream's `vault.open`): `None` once
    /// its subject's key is shredded.
    #[must_use]
    pub fn open<T: Clone>(&self, sealed: &Sealed<T>) -> Option<T> {
        self.rt.read_access_with(|| Resource::Subject(sealed.subject().into()));
        self.rt.state().vault.open(sealed)
    }

    /// Seal a value for a subject against the runtime's vault, refusing a
    /// shredded subject with [`SubjectShredded`].
    ///
    /// # Errors
    /// [`SubjectShredded`] when the subject's key was shredded and not shredded for reuse.
    pub fn try_seal<T>(
        &self,
        subject: impl Into<String>,
        value: impl Into<T>,
    ) -> Result<Sealed<T>, SubjectShredded> {
        let subject = subject.into();
        self.rt.read_access_with(|| Resource::Subject(subject.as_str().into()));
        self.rt.state().vault.seal(subject, value)
    }

    /// Seal a value for a subject in server code (upstream's `vault.seal`),
    /// as the story's vault seals what a command carries: it encrypts
    /// nothing, so the value is [`Sealed::in_test`]'s.
    #[must_use]
    pub fn seal<T>(subject: impl Into<String>, value: T) -> Sealed<T> {
        Sealed::in_test(subject, value)
    }

    /// Seal every value `value` carries that is still plain (made with
    /// [`Sealed::plain`]), as the runtime seals what a command carries as it
    /// arrives: upstream's `vault.settle` for one sealed value, and Model.ts
    /// `settle` for a whole one. A value already sealed stays as it is.
    #[must_use]
    pub fn settle<M: Message>(mut value: M) -> M {
        value.seal(&mut Seal::new());
        value
    }

    /// Run the model's rewrite `key` on `stream`, with its input and options:
    /// see the typed `rewrite_with`.
    pub(crate) async fn rewrite_val(
        &self,
        stream: &StreamRef,
        key: &Key,
        input: &Val,
        options: RewriteOptions,
    ) -> Result<RewriteReceipt, InvariantBroken> {
        // It writes the instance's stream: in a saga, a step of its own.
        self.step(|| format!("rewrite {key}")).await;
        // The caller's, or this task's next (upstream's `commandIdFor`).
        let rewrite_id = options.rewrite_id.unwrap_or_else(|| self.next_id());
        let run = RewriteRun { stream, key, input, rewrite_id: &rewrite_id };
        let outcome = (self.rt.state_mut()).rewrite(&self.rt, &run, self.parent());
        match outcome {
            Ok(receipt) => Ok(receipt),
            Err(RewriteFailure::Refused(broken)) => Err(broken),
            Err(defect) => die(&self.rt, defect.to_string()).await,
        }
    }

    /// Compact `stream` with the model's compaction `key`: see the typed `compact`.
    pub(crate) async fn compact_val(
        &self,
        stream: &StreamRef,
        key: &Key,
    ) -> Result<CompactReceipt, CompactionLossy> {
        self.step(|| format!("compact {key}")).await;
        let outcome = (self.rt.state_mut()).compact(&self.rt, stream, key, self.parent());
        match outcome {
            Ok(receipt) => Ok(receipt),
            Err(RewriteFailure::Refused(lossy)) => Err(lossy),
            Err(defect) => die(&self.rt, defect.to_string()).await,
        }
    }

    /// The model as it stands, having read `resource` (an instance's
    /// stream, a view key, a stream key): what a read of a state, a view or a
    /// stream key goes through.
    pub(crate) fn reading(&self, resource: Resource) -> std::cell::Ref<'_, Inner> {
        self.rt.read_access(resource);
        self.rt.state()
    }

    /// What `found` found in the model; a block it does not hold ends the task with a defect.
    pub(crate) async fn held<T>(&self, found: Result<T, NotInModel>) -> T {
        match found {
            Ok(found) => found,
            Err(why) => die(&self.rt, why.to_string()).await,
        }
    }
}
