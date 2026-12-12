//! Models defined at run time, with blocks named by name, values erased and callbacks that may
//! fault: the `Counter` and `Diary` models the topics share are here.

mod checks;
mod declarations;
mod enforced_invariants;
mod envelopes;
mod hosts;
mod judging;
mod reads;
mod runs;
mod sealing;
mod stories;
mod telemetry;
mod twins;

use crate::block::{Name, Origin, StreamRef};
use crate::context::ContextKey;
use crate::driver::InMemory;
use crate::dynamic::{
    AggregateSpec, CommandSpec, DynStory, EntryVal, Fault, Halt, InputVal, ModelSpec, OperationRef,
    OperationSpec, PolicyHandler, PolicySourceSpec, PolicySpec, ProjectionHandler,
    ProjectionSourceSpec, ProjectionSpec, QueryHandler, QuerySpec, ReadGuard, ReadRequest,
    RewriteSpec, Rewriter, SagaHandler, SagaSpec, ServiceKey, StreamSpec, Val, ViewSourceSpec,
    ViewSpec,
};
use crate::effects::Effects;
use crate::message::{Defect, Exit, Message};
use crate::model::Services;
use crate::query::Ask;
use crate::story::{StoryFailure, story};
use crate::stream::StreamWrites;
use crate::vault::{Seal, Sealed};
use std::fmt;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;

/// A message of a model defined at run time: a tag, an instance id and a number.
#[derive(Clone, PartialEq)]
struct Msg {
    tag: &'static str,
    id: &'static str,
    n: i64,
}

impl fmt::Debug for Msg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.tag, self.n)
    }
}

/// It holds nothing sealed.
impl Message for Msg {
    fn tag(&self) -> &str {
        self.tag
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

fn msg(tag: &'static str, id: &'static str, n: i64) -> Val {
    Val::new(Msg { tag, id, n })
}

/// A policy `Shouting` that sends `Shout` after each `Added`.
fn shouting(model: ModelSpec) -> ModelSpec {
    let shouting: PolicyHandler = Rc::new(|_, cx: Effects, _| {
        Box::pin(async move {
            drop(cx.send_val(msg("Shout", "c-1", 1)).await);
        })
    });
    model.policy(
        PolicySpec::new("Shouting", move |_| Ok(shouting.clone())).source(
            PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                .reacts(|event: &Val| Ok(event.tag() == "Added")),
        ),
    )
}

fn of(value: &Val) -> &Msg {
    value.downcast_ref::<Msg>().expect("a Msg")
}

fn counter() -> StreamRef {
    StreamRef::aggregate("Counter", "c-1")
}

fn score() -> OperationRef {
    OperationRef::new("Scorer", "score")
}

/// A command of `Counter` that records its number as `event`.
fn recording(command: &'static str, event: &'static str) -> CommandSpec {
    CommandSpec::new(
        command,
        |command: &Val| Ok(of(command).id.to_string()),
        move |_: &Val, command: &Val, _: &_| {
            let command = of(command);
            if command.n <= 0 {
                return Ok(Exit::Failure(msg("NotPositive", command.id, command.n)));
            }
            Ok(Exit::Success(vec![msg(event, command.id, command.n)]))
        },
        |state: &Val, _: &[Val], _: &Val| Ok(msg("Count", "", of(state).n)),
    )
}

/// After each `Added`, score it with `Scorer.score` (holding its turn
/// while it does, as a host's policy does), then note the score.
fn scoring() -> PolicyHandler {
    Rc::new(|_: usize, cx: crate::effects::Effects, trigger| {
        Box::pin(async move {
            let added = of(&trigger.event).clone();
            // A host wakes the task once its own work settles: here, at once.
            poll_fn(|context| {
                context.waker().wake_by_ref();
                Poll::Ready(())
            })
            .await;
            cx.hold().await;
            // A policy's call is never interrupted; a refused score notes nothing.
            let Ok(Ok(scored)) = cx.call_op(&score(), msg("Score", added.id, added.n)).await else {
                return;
            };
            let noted = msg("Note", added.id, of(&scored).n);
            drop(cx.send_val(noted).await);
        })
    })
}

/// Waits for `Go`, and completes with its number.
fn waiting() -> SagaHandler {
    Rc::new(|cx: crate::effects::Effects, _: String, _: Val| {
        Box::pin(async move {
            let Ok(go) = cx.wait_signal(&Name::from("Go")).await else {
                return cx.interrupted().await;
            };
            Ok(msg("Done", "", of(&go).n))
        })
    })
}

/// The count of the instance a query names.
fn count_of() -> QueryHandler {
    Rc::new(|input: &Val, ask: &Ask<'_>| {
        let id = of(input).id;
        let count = ask
            .world()
            .aggregate_states("Counter")
            .find(|(instance, _)| *instance == id)
            .map_or_else(|| msg("Count", id, 0), |(_, state)| state.clone());
        Ok(Exit::Success(count))
    })
}

fn model() -> ModelSpec {
    ModelSpec::new("Counter")
        .aggregate(
            AggregateSpec::new(
                "Counter",
                msg("Count", "", 0),
                |state: &mut Val, event: &Val, _: &_| {
                    let n = of(event).n;
                    let state = state
                        .make_mut::<Msg>()
                        .ok_or_else(|| Fault::new("a Counter holds another state"))?;
                    state.n += n;
                    Ok(())
                },
            )
            .events(["Added", "Noted"])
            .command(recording("Add", "Added"))
            .command(recording("Note", "Noted"))
            .command(CommandSpec::new(
                "Boom",
                |command: &Val| Ok(of(command).id.to_string()),
                |_: &Val, _: &Val, _: &_| {
                    Err(Fault::new("decide threw").with_payload(Rc::new("the host's error")))
                },
                |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
            )),
        )
        .view(ViewSpec::new("Totals").initial(msg("Total", "", 0)).source(totalling()))
        .policy(
            PolicySpec::new("Scoring", |_| Ok(scoring())).source(
                PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                    .reacts(|event: &Val| Ok(event.tag() == "Added")),
            ),
        )
        .operation(OperationSpec::new("Scorer", "score"))
        .saga(SagaSpec::new("Waiter", |_| Ok(waiting())))
        .query(QuerySpec::single("CountOf", |_| Ok(count_of())))
}

/// A view's source that adds up each counter's numbers.
fn totalling() -> ViewSourceSpec {
    ViewSourceSpec::new(Origin::Aggregate(Name::from("Counter"))).fold(
        |state: &mut Val, folding| {
            let n = of(folding.event).n;
            let state =
                state.make_mut::<Msg>().ok_or_else(|| Fault::new("a total of another type"))?;
            state.n += n;
            Ok(())
        },
    )
}

/// Run a host until it is idle.
fn settle(host: &crate::host::Host) {
    crate::host::block_on(host.settle()).unwrap();
}

/// Who reads what `guarded` adds, as a host or a story provides it by name.
fn reader() -> ContextKey {
    named_context("Reader")
}

/// The request context a model defined at run time provides by its name.
fn named_context(name: &'static str) -> ContextKey {
    let name = Name::from(name);
    ContextKey { key: ServiceKey::Named(name.clone()), name }
}

/// What `guarded` adds declares: a `Reader`, and that it rejects.
fn read_by_reader<S>() -> ReadGuard<S> {
    ReadGuard::new().context(reader()).rejects()
}

/// The validator of what `guarded` adds: "sam" reads it, anyone else is refused.
fn only_sam(services: &Services) -> Exit<(), Val> {
    let by = services.service(&reader().key).and_then(|by| by.downcast_ref::<&str>());
    if by == Some(&"sam") { Exit::Success(()) } else { Exit::Failure(msg("NotYours", "", 0)) }
}

/// Appends each of a counter's events to its key of the stream `Counted`.
struct Counting;

impl ProjectionHandler for Counting {
    fn project(
        &self,
        _: usize,
        input: &InputVal<'_>,
        appends: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        appends.append_to(&StreamSpec::new("Counted"), input.event.clone());
        Ok(Ok(()))
    }
    fn rewriter(&self, _: usize) -> Option<Rewriter<'_>> {
        None
    }
}

/// The counter, with a view `Guarded` of its total and a stream `Counted` of
/// its events, which a `Reader` reads, and only "sam".
fn guarded() -> ModelSpec {
    let view_read =
        |_: &ReadRequest<'_>, _: Option<&Val>, services: &Services| Ok(only_sam(services));
    let stream_read =
        |_: &ReadRequest<'_>, _: Option<&EntryVal>, services: &Services| Ok(only_sam(services));
    model()
        .view(
            ViewSpec::new("Guarded")
                .initial(msg("Total", "", 0))
                .source(totalling())
                .guarded(read_by_reader().validator(move |_| Ok(Rc::new(view_read)))),
        )
        .stream(
            StreamSpec::new("Counted")
                .guarded(read_by_reader().validator(move |_| Ok(Rc::new(stream_read)))),
        )
        .projection(
            ProjectionSpec::new("Counting", |_| Ok(Rc::new(Counting)))
                .source(ProjectionSourceSpec::new(Origin::Aggregate(Name::from("Counter"))))
                .writes(StreamSpec::new("Counted")),
        )
}

fn in_memory() -> InMemory {
    InMemory::new(model().build().expect("the model is well defined")).stub_operation(&score())
}

fn failure(story: &DynStory) -> StoryFailure {
    match story.outcome_on(&in_memory()) {
        Err(Halt::Failed(failure)) => failure,
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

/// What a story touched: each stream, and the tags of its events.
fn touched(failed: &StoryFailure) -> Vec<(StreamRef, Vec<&str>)> {
    failed
        .events()
        .iter()
        .map(|(stream, tags)| (stream.clone(), tags.iter().map(String::as_str).collect()))
        .collect()
}

/// A diary's commands and its event, as a model defined at run time holds
/// them: a note, sealed under the diary's key, or still plain.
#[derive(Clone, Debug, PartialEq, Message)]
enum Diary {
    /// Write the note the command carries.
    Write {
        id: String,
        note: Option<Sealed<String>>,
    },
    /// Write a note made plain in `decide`, which no command carried.
    Leak {
        id: String,
    },
    Wrote {
        id: String,
        note: Option<Sealed<String>>,
    },
}

fn diary_of(value: &Val) -> Result<&Diary, Fault> {
    value.downcast_ref::<Diary>().ok_or_else(|| Fault::new("not a Diary"))
}

fn diary() -> StreamRef {
    StreamRef::aggregate("Diary", "d-1")
}

#[story]
fn wrote(note: Sealed<String>) -> Val {
    Val::new(Diary::Wrote { id: "d-1", note: Some(note) })
}

fn plain_note() -> Sealed<String> {
    Sealed::plain("d-1", "a secret")
}

fn sealed_note() -> Sealed<String> {
    Sealed::in_test("d-1", "a secret")
}

/// A model of `Diary`, with what `more` adds. Neither command names what it
/// carries to be sealed: the runtime seals each through its value.
fn diaries(more: impl FnOnce(ModelSpec) -> ModelSpec) -> InMemory {
    let id = |command: &Val| match diary_of(command)? {
        Diary::Write { id, .. } | Diary::Leak { id } | Diary::Wrote { id, .. } => Ok(id.clone()),
    };
    let diary = AggregateSpec::new("Diary", Val::unit(), |_: &mut Val, _: &Val, _: &_| Ok(()))
        .events(["Wrote"])
        .command(CommandSpec::new(
            "Write",
            id,
            |_: &Val, command: &Val, _: &_| match diary_of(command)? {
                Diary::Write { id, note } => Ok(Exit::Success(vec![Val::new(Diary::Wrote {
                    id: id.clone(),
                    note: note.clone(),
                })])),
                _ => Err(Fault::new("not a Write")),
            },
            |_: &Val, _: &[Val], _: &Val| Ok(Val::unit()),
        ))
        .command(CommandSpec::new(
            "Leak",
            id,
            |_: &Val, _: &Val, _: &_| Ok(Exit::Success(vec![wrote(plain_note())])),
            |_: &Val, _: &[Val], _: &Val| Ok(Val::unit()),
        ));
    let model = more(ModelSpec::new("Diaries").aggregate(diary))
        .build()
        .expect("the model is well defined");
    InMemory::new(model)
}

/// Appends a note to the stream `Notes` for each input, and replaces it
/// with another for each rewritten one when it `follows` rewrites.
struct Copier {
    appends: Sealed<String>,
    replaces: Sealed<String>,
    follows: bool,
}

impl ProjectionHandler for Copier {
    fn project(
        &self,
        _: usize,
        _: &InputVal<'_>,
        appends: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        appends.append_to(&StreamSpec::new("Notes"), wrote(self.appends.clone()));
        Ok(Ok(()))
    }
    fn rewriter(&self, _: usize) -> Option<Rewriter<'_>> {
        self.follows.then(|| -> Rewriter<'_> {
            Box::new(|_, replaces| {
                replaces.replace_in(&StreamSpec::new("Notes"), vec![wrote(self.replaces.clone())]);
                Ok(Ok(()))
            })
        })
    }
}

/// `Diary` with a `Copier` each run builds with `copier`, and the rewrite
/// `Reword`, which rewords every note.
fn copying_with(copier: impl Fn() -> Copier + 'static) -> impl FnOnce(ModelSpec) -> ModelSpec {
    move |model| {
        model
            .stream(StreamSpec::new("Notes"))
            .projection(
                ProjectionSpec::new("Copier", move |_| Ok(Rc::new(copier())))
                    .source(ProjectionSourceSpec::new(Origin::Aggregate(Name::from("Diary"))))
                    .writes(StreamSpec::new("Notes")),
            )
            .rewrite(RewriteSpec::new("Reword", "Diary").event(|_: &Val, _: &Val, _: &_| {
                Ok(Ok(Some(wrote(Sealed::in_test("d-1", "reworded")))))
            }))
    }
}
