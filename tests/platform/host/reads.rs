//! A client's reads through a host (upstream's Api.test.ts, Projection.test.ts and View.test.ts): a
//! view or a stream that guards its reads is judged by its validator, by the caller's request
//! context, and a command answers once its views have applied it.

use super::settle;
use alchemy_domain_test::host::{Caller, Host, HostError, SendOptions};
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::stream::{Entry, Stream};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Fold, Folds, Handles, Int, Message, Model, Replies,
    RequestContext, Str, View, story,
};
use bank_domain::{
    Account, AccountCard, AccountCards, AccountSummary, CardEvent, CurrentActor, DepositMoney,
    NotOwner, OpenAccount, bank,
};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::rc::Rc;

/// Who writes and reads a note, as a session middleware would provide it.
#[derive(Clone, Debug, PartialEq, Message)]
struct Author(&'static str);

impl RequestContext for Author {}

#[derive(Clone, Debug, PartialEq, Message)]
struct NotYours;

#[derive(Clone, Debug, PartialEq, Message)]
enum NoteEvent {
    Written { text: String, by: String },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct Text {
    text: String,
    by: Option<String>,
}

impl Text {
    fn after(event: &NoteEvent) -> Text {
        let NoteEvent::Written { text, by } = event;
        Text { text: text.clone(), by: Some(by.clone()) }
    }
}

#[derive(Debug, Block)]
struct Note;

impl Aggregate for Note {
    type State = Text;
    type Event = NoteEvent;
    type Commands = Write;
    fn evolve(_: Text, event: &NoteEvent, _: &Envelope<'_>) -> Text {
        Text::after(event)
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = Author, reply = String)]
struct Write {
    id: &'static str,
    text: &'static str,
}

impl Handles<Write> for Note {
    fn target(command: &Write) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &Text,
        command: &Write,
        cx: &Cx<'_, Author>,
    ) -> Result<Vec<NoteEvent>, Infallible> {
        let by = cx.context().0.to_string();
        Ok(vec![NoteEvent::Written { text: command.text.to_string(), by }])
    }
}

impl Replies<Write> for Note {
    fn reply(note: &Text, _: &Write) -> String {
        note.by.clone().unwrap_or_default()
    }
}

/// A note, read by its author alone.
#[derive(Debug, View)]
#[view(state = Text, sources(Note), context = Author, rejection = NotYours)]
struct NoteView;

/// A note's text: anyone with a session reads it, unless its author is suspended.
#[derive(Debug, View)]
#[view(state = Text, sources(Note), context = Author, rejection = NotYours)]
struct NoteText;

macro_rules! note_view {
    ($view:ident) => {
        impl Folds<Note> for $view {
            fn fold(_: Text, fold: &Fold<'_, Note>) -> Text {
                Text::after(fold.event)
            }
        }
    };
}

note_view!(NoteView);
note_view!(NoteText);

impl Validates<NoteView> for NoteView {
    fn validate(
        &self,
        read: &ReadRequest<'_, Author>,
        note: Option<&Text>,
    ) -> Result<(), NotYours> {
        match note.and_then(|note| note.by.as_deref()) {
            Some(by) if by != read.context().0 => Err(NotYours),
            _ => Ok(()),
        }
    }
}

/// Authors an editor has suspended: kept outside the model.
struct Suspended(BTreeSet<&'static str>);

/// What judges a `NoteText` read: the run's suspended authors, taken once.
struct Unsuspended {
    suspended: Rc<Suspended>,
}

impl Validates<NoteText> for Unsuspended {
    fn validate(&self, _: &ReadRequest<'_, Author>, note: Option<&Text>) -> Result<(), NotYours> {
        match note.and_then(|note| note.by.as_deref()) {
            Some(by) if self.suspended.0.contains(by) => Err(NotYours),
            _ => Ok(()),
        }
    }
}

fn notes() -> Host {
    let model = Model::builder("Notes")
        .aggregate(Note)
        .view(NoteView)
        .view(NoteText.validated_by(|resources| Unsuspended {
            suspended: resources.shared_with(|| Suspended(BTreeSet::from(["kim"]))),
        }))
        .build()
        .expect("the notes model");
    Host::builder(model).build().unwrap()
}

fn written(text: &str, by: &str) -> Text {
    Text { text: text.into(), by: Some(by.into()) }
}

/// What a write by `author` replies.
fn write(host: &Host, author: &Caller, id: &'static str, text: &'static str) -> String {
    let receipt = host.send_with(Write { id, text }, SendOptions::default().by(author.clone()));
    receipt.unwrap().reply
}

/// Upstream: Api.test.ts "clientInProcess calls an Api in process, through every entry's
/// middleware", but the middleware's `Unauthenticated` (headers are not ported): a read with no
/// author dies, naming the context it lacks.
#[test]
#[story]
fn a_view_is_read_as_its_validator_judges_the_caller() {
    let host = notes();
    let (sam, kim) = (Caller::new().provide(Author("sam")), Caller::new().provide(Author("kim")));
    assert_eq!(write(&host, &sam, "n-1", "hi"), "sam");
    settle(&host);
    assert_eq!(host.view_as(NoteView, "n-1", &sam).unwrap(), Some(written("hi", "sam")));
    let refused = host.view_as(NoteView, "n-1", &kim);
    assert!(matches!(refused, Err(HostError::Rejected(NotYours))), "{refused:?}");
    let Err(HostError::Defect(defect)) = host.view_as(NoteView, "n-1", &Caller::new()) else {
        panic!("a read without an author dies");
    };
    assert_eq!(
        defect.to_string(),
        "NoteView needs the request context Author, and was read without it"
    );
}

/// Upstream: View.test.ts "a strong command answers once its views have applied it, in process":
/// every command is strong here, so its view holds it before any settle.
#[test]
#[story]
fn a_command_answers_once_its_views_have_applied_it() {
    let host = notes();
    let sam = Caller::new().provide(Author("sam"));
    write(&host, &sam, "n-1", "hi");
    assert_eq!(host.view(NoteView, "n-1").unwrap(), Some(written("hi", "sam")));
}

/// Upstream: Api.test.ts "validate reads a service its Layer resolved, traced as
/// Domain.validate" (its span: telemetry/reads.rs).
#[test]
#[story]
fn a_validator_reads_what_its_run_resolved() {
    let host = notes();
    let (sam, kim) = (Caller::new().provide(Author("sam")), Caller::new().provide(Author("kim")));
    write(&host, &sam, "t-1", "hi");
    write(&host, &kim, "t-2", "spam");
    settle(&host);
    assert_eq!(host.view_as(NoteText, "t-1", &kim).unwrap(), Some(written("hi", "sam")));
    let suspended = host.view_as(NoteText, "t-2", &sam);
    assert!(matches!(suspended, Err(HostError::Rejected(NotYours))), "{suspended:?}");
}

/// Upstream: Projection.test.ts "serves a stream through an Api, judged by validate", on the
/// bank's `AccountCard`, but a feed of its events (not ported) and a page of its list.
#[test]
#[story]
fn a_stream_is_peeked_at_and_listed_as_its_validator_judges_the_caller() {
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    let kim = Caller::new().provide(CurrentActor::Customer("kim"));
    let agent = Caller::new().provide(CurrentActor::Agent("support-7"));
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 40 }).unwrap();
    settle(&host);
    let latest = host.peek_as(AccountCard, "a-1", &sam).unwrap().expect("a card");
    assert_eq!(
        latest.event,
        CardEvent::CardChanged { customer_id: "sam", owner: "sam", balance: 40, frozen: false }
    );
    let refused = host.peek_as(AccountCard, "a-1", &kim);
    assert!(matches!(refused, Err(HostError::Rejected(NotOwner))), "{refused:?}");
    host.send(DepositMoney { account_id: "a-1", amount: 2 }).unwrap();
    settle(&host);
    let balances = |caller| -> Result<Vec<Int>, HostError<NotOwner>> {
        let entries = host.entries_as(AccountCard, "a-1", caller)?;
        Ok(entries
            .into_iter()
            .map(|entry| match entry.event {
                CardEvent::CardChanged { balance, .. } => balance,
            })
            .collect())
    };
    assert_eq!(balances(&sam).unwrap(), [Int::new(40), Int::new(42)]);
    assert_eq!(balances(&agent).unwrap().len(), 2);
    assert!(matches!(balances(&kim), Err(HostError::Rejected(NotOwner))));
    let summary = host.view_as(AccountSummary, "a-1", &kim);
    assert!(matches!(summary, Err(HostError::Rejected(NotOwner))), "{summary:?}");
    // An account no one opened is no one's: anyone reads it, as empty.
    assert_eq!(host.view_as(AccountSummary, "a-9", &kim).unwrap(), None);
}

/// What judges an `AccountCard` read in place of the card's own validator: agents alone.
struct AgentsOnly;

impl Validates<Entry<AccountCard>> for AgentsOnly {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        _: Option<&Entry<AccountCard>>,
    ) -> Result<(), NotOwner> {
        match read.context() {
            CurrentActor::Agent(_) => Ok(()),
            _ => Err(NotOwner),
        }
    }
}

/// A stream registered with another validator is judged by that one, not by its own: agents
/// alone read the cards, their owner refused.
#[test]
#[story]
fn a_stream_registered_with_another_validator_is_judged_by_it() {
    let model = Model::builder("Cards")
        .aggregate(Account)
        .view(AccountSummary)
        .projection(|_| AccountCards)
        .stream(AccountCard.validated_by(|_| AgentsOnly))
        .build()
        .unwrap();
    let host = Host::builder(model).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 40 }).unwrap();
    settle(&host);
    let agent = Caller::new().provide(CurrentActor::Agent("support-7"));
    let latest = host.peek_as(AccountCard, "a-1", &agent).unwrap().expect("a card");
    assert_eq!(
        latest.event,
        CardEvent::CardChanged { customer_id: "sam", owner: "sam", balance: 40, frozen: false }
    );
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    let refused = host.peek_as(AccountCard, "a-1", &sam);
    assert!(matches!(refused, Err(HostError::Rejected(NotOwner))), "{refused:?}");
}

#[test]
#[story]
fn a_read_from_inside_the_model_is_not_judged() {
    let sam = SendOptions::default().by(Caller::new().provide(CurrentActor::Customer("sam")));
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("kim")).build().unwrap();
    let open = OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" };
    host.send_with(open, sam).unwrap();
    settle(&host);
    let refused = host.view_as(AccountSummary, "a-1", &Caller::new());
    assert!(matches!(refused, Err(HostError::Rejected(NotOwner))), "{refused:?}");
    let summary = host.view(AccountSummary, "a-1").unwrap().expect("a summary");
    assert_eq!(summary.customer_id, Some(Str::new("sam")));
}

/// Another aggregate that calls itself `Note`.
#[derive(Debug, Block)]
#[block(name = "Note")]
struct OtherNote;

impl Aggregate for OtherNote {
    type State = Text;
    type Event = NoteEvent;
    type Commands = ();
    fn evolve(text: Text, _: &NoteEvent, _: &Envelope<'_>) -> Text {
        text
    }
}

/// Upstream's client offers only the model's blocks, so its read of another does not type-check:
/// here the read is refused, naming what the model lacks.
#[test]
#[story]
fn a_read_of_a_block_the_model_does_not_hold_is_refused() {
    let host = notes();
    let account = Account::at("a-1");
    let refused = [
        host.state(&account).unwrap_err(),
        host.version(&account).unwrap_err(),
        host.events(&account).unwrap_err(),
        host.view(AccountSummary, "a-1").unwrap_err(),
        host.entries(AccountCard, "a-1").unwrap_err(),
        host.state(&OtherNote::at("n-1")).unwrap_err(),
    ];
    assert_eq!(
        refused.map(|why| why.to_string()),
        [
            "the model Notes has no aggregate Account",
            "the model Notes has no aggregate Account",
            "the model Notes has no aggregate Account",
            "the model Notes has no view AccountSummary",
            "the model Notes has no stream AccountCard",
            "the model Notes has an aggregate Note of another type",
        ]
    );
}
