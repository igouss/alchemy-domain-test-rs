//! Closing the books (upstream's Books.test.ts): closing a period's book opens the next and
//! archives it by a compaction; a closed book is removed once it need not be kept.

use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::{Batch, Compaction, Compacts, Rewrite};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Folds, Handles, InMemory,
    Message, Model, Policy, Reacts, Story, Trigger, View, story, variants,
};
use std::cell::RefCell;
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct BookState {
    pub balance: i64,
    pub opened: bool,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum BookEvent {
    BookOpened { brought_forward: i64, balance_after: i64 },
    Posted { amount: i64, balance_after: i64 },
    BookClosed { balance: i64, next: String },
    BookArchived { state: BookState },
}

#[derive(Debug, Block)]
pub(super) struct Book;
impl Aggregate for Book {
    type State = BookState;
    type Event = BookEvent;
    type Commands = (OpenBook, Post, CloseBook);
    fn evolve(book: BookState, event: &BookEvent, _: &Envelope<'_>) -> BookState {
        match event {
            BookEvent::BookOpened { balance_after, .. } => {
                BookState { opened: true, balance: *balance_after, ..book }
            }
            BookEvent::Posted { balance_after, .. } => {
                BookState { balance: *balance_after, ..book }
            }
            BookEvent::BookClosed { .. } => BookState { closed: true, ..book },
            BookEvent::BookArchived { state } => state.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct OpenBook {
    pub book_id: String,
    pub brought_forward: i64,
}
impl Handles<OpenBook> for Book {
    fn target(command: &OpenBook) -> String {
        command.book_id.clone()
    }
    fn decide(book: &BookState, cmd: &OpenBook, _: &Cx<'_>) -> Result<Vec<BookEvent>, Infallible> {
        if book.opened {
            return Ok(vec![]);
        }
        Ok(vec![BookEvent::BookOpened {
            brought_forward: cmd.brought_forward,
            balance_after: book.balance + cmd.brought_forward,
        }])
    }
    fn reply(_: &BookState, _: &OpenBook) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct BookIsClosed;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = BookIsClosed)]
pub(super) struct Post {
    pub book_id: String,
    pub amount: i64,
}
impl Handles<Post> for Book {
    fn target(command: &Post) -> String {
        command.book_id.clone()
    }
    fn decide(book: &BookState, cmd: &Post, _: &Cx<'_>) -> Result<Vec<BookEvent>, BookIsClosed> {
        if book.closed {
            return Err(BookIsClosed);
        }
        Ok(vec![BookEvent::Posted { amount: cmd.amount, balance_after: book.balance + cmd.amount }])
    }
    fn reply(_: &BookState, _: &Post) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct CloseBook {
    pub book_id: String,
    pub next: String,
}
impl Handles<CloseBook> for Book {
    fn target(command: &CloseBook) -> String {
        command.book_id.clone()
    }
    fn decide(book: &BookState, cmd: &CloseBook, _: &Cx<'_>) -> Result<Vec<BookEvent>, Infallible> {
        if book.closed {
            return Ok(vec![]);
        }
        Ok(vec![BookEvent::BookClosed { balance: book.balance, next: cmd.next.clone() }])
    }
    fn reply(_: &BookState, _: &CloseBook) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct Lines {
    pub balance: i64,
    pub entries: u32,
    pub closed: bool,
}

#[derive(Debug, View)]
#[view(state = Lines, sources(Book))]
pub(super) struct Statement;
impl Folds<Book> for Statement {
    fn fold(statement: Lines, fold: &Fold<'_, Book>) -> Lines {
        match fold.event {
            BookEvent::BookOpened { balance_after, .. } => {
                Lines { balance: *balance_after, ..statement }
            }
            BookEvent::Posted { balance_after, .. } => {
                Lines { balance: *balance_after, entries: statement.entries + 1, ..statement }
            }
            BookEvent::BookClosed { .. } => Lines { closed: true, ..statement },
            BookEvent::BookArchived { state } => {
                Lines { balance: state.balance, closed: state.closed, ..statement }
            }
        }
    }
}

/// Opens the book a closed one names, with its balance brought forward.
#[derive(Debug, Policy)]
#[policy(sources(Book))]
pub(super) struct OpenNextBook;
impl Reacts<Book> for OpenNextBook {
    fn reacts_to(event: &BookEvent) -> bool {
        matches!(event, BookEvent::BookClosed { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Book>) {
        if let BookEvent::BookClosed { balance, next } = trigger.event {
            let _ = cx.send(OpenBook { book_id: next, brought_forward: balance }).await;
        }
    }
}

/// Rolls a book's history up into one event that carries its state.
#[derive(Debug, Block)]
pub(super) struct ArchiveBook;
impl Compaction for ArchiveBook {
    type Aggregate = Book;
    fn rollup(book: &BookState, _: &str, _: u64) -> Vec<BookEvent> {
        vec![BookEvent::BookArchived { state: book.clone() }]
    }
}
impl Compacts<ArchiveBook> for ArchiveBook {}

/// Archives a book as it closes.
#[derive(Debug, Policy)]
#[policy(sources(Book))]
pub(super) struct ArchiveClosedBook;
impl Reacts<Book> for ArchiveClosedBook {
    fn reacts_to(event: &BookEvent) -> bool {
        matches!(event, BookEvent::BookClosed { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Book>) {
        match cx.compact(&trigger.source, ArchiveBook).await {
            Ok(_) => {}
            Err(lossy) => cx.defect(lossy.to_string()).await,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
pub(super) struct DropBook;
impl Rewrite for DropBook {
    type Aggregate = Book;
    const DELETES: bool = true;
}

/// Names another book as the one a closed book opens next.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub(super) struct RenameNext {
    pub next: String,
}
impl Rewrite for RenameNext {
    type Aggregate = Book;
    const CHANGES: Variants<BookEvent> = variants![BookEvent::BookClosed];
    fn event(&self, event: &BookEvent, _: &Envelope<'_>) -> Option<BookEvent> {
        Some(match event {
            BookEvent::BookClosed { balance, .. } => {
                BookEvent::BookClosed { balance: *balance, next: self.next.clone() }
            }
            other => other.clone(),
        })
    }
}

fn books() -> InMemory {
    InMemory::new(
        Model::builder("Books")
            .aggregate(Book)
            .view(Statement)
            .policy(|_| OpenNextBook)
            .policy(|_| ArchiveClosedBook)
            .compaction(ArchiveBook, |_| ArchiveBook)
            .rewrite::<DropBook>()
            .build()
            .unwrap(),
    )
}

/// The same books, kept whole until they are removed.
fn kept_books() -> InMemory {
    InMemory::new(kept())
}

fn kept() -> Model {
    Model::builder("KeptBooks")
        .aggregate(Book)
        .view(Statement)
        .policy(|_| OpenNextBook)
        .rewrite::<DropBook>()
        .rewrite::<RenameNext>()
        .build()
        .unwrap()
}

fn january() -> Ref<Book> {
    Book::at("a-1.2026-01")
}

fn february() -> Ref<Book> {
    Book::at("a-1.2026-02")
}

/// Upstream: Books.test.ts "closing a book opens the next one, archives it, and it can still be removed"
#[test]
#[story]
fn closing_a_book_opens_the_next_one_archives_it_and_it_can_still_be_removed() {
    Story::new()
        .given(
            &january(),
            [
                BookEvent::Posted { amount: 500, balance_after: 500 },
                BookEvent::Posted { amount: -120, balance_after: 380 },
            ],
        )
        .when(CloseBook { book_id: "a-1.2026-01", next: "a-1.2026-02" })
        .then(&february(), [BookEvent::BookOpened { brought_forward: 380, balance_after: 380 }])
        .state(&january(), BookState { balance: 380, opened: false, closed: true })
        .view(Statement, "a-1.2026-01", Lines { balance: 380, entries: 2, closed: true })
        .when(Post { book_id: "a-1.2026-02", amount: 20 })
        .then(&february(), [BookEvent::Posted { amount: 20, balance_after: 400 }])
        .view(Statement, "a-1.2026-02", Lines { balance: 400, entries: 1, closed: false })
        .when(Post { book_id: "a-1.2026-01", amount: 1 })
        .rejected(BookIsClosed)
        // Removed once it no longer has to be kept: the statement goes with it.
        .rewrite(&january(), DropBook)
        .view_none(Statement, "a-1.2026-01")
        .view(Statement, "a-1.2026-02", Lines { balance: 400, entries: 1, closed: false })
        .check_on(&books());
}

/// Upstream: Books.test.ts "a closed book that is removed leaves the next one as it is"
#[test]
#[story]
fn a_closed_book_that_is_removed_leaves_the_next_one_as_it_is() {
    Story::new()
        .given(&january(), [BookEvent::Posted { amount: 500, balance_after: 500 }])
        .when(CloseBook { book_id: "a-1.2026-01", next: "a-1.2026-02" })
        .then(&january(), [BookEvent::BookClosed { balance: 500, next: "a-1.2026-02" }])
        .then(&february(), [BookEvent::BookOpened { brought_forward: 500, balance_after: 500 }])
        .view(Statement, "a-1.2026-01", Lines { balance: 500, entries: 1, closed: true })
        .when(Post { book_id: "a-1.2026-01", amount: 1 })
        .rejected(BookIsClosed)
        .rewrite(&january(), DropBook)
        .view_none(Statement, "a-1.2026-01")
        .view(Statement, "a-1.2026-02", Lines { balance: 500, entries: 0, closed: false })
        .check_on(&kept_books());
}

#[test]
#[story]
fn a_policy_is_not_told_of_a_rewrite_of_the_event_it_reacted_to() {
    let host = Host::builder(kept()).build().unwrap();
    host.send(Post { book_id: "a-1.2026-01", amount: 500 }).unwrap();
    host.send(CloseBook { book_id: "a-1.2026-01", next: "a-1.2026-02" }).unwrap();
    block_on(host.settle()).unwrap();
    host.rewrite(&january(), RenameNext { next: "a-1.2026-03" }).unwrap();
    block_on(host.settle()).unwrap();
    let closed: Vec<BookEvent> =
        host.events(&january()).unwrap().into_iter().map(|stored| stored.event).collect();
    assert_eq!(
        closed,
        [
            BookEvent::Posted { amount: 500, balance_after: 500 },
            BookEvent::BookClosed { balance: 500, next: "a-1.2026-03" },
        ]
    );
    assert_eq!(host.events(&february()).unwrap().len(), 1);
    assert_eq!(host.events(&Book::at("a-1.2026-03")).unwrap(), []);
    assert_eq!(host.failures(), Vec::new());
}

/// The events a run's archive of books has kept, oldest first.
#[derive(Debug, Default)]
struct Shelf(RefCell<Vec<BookEvent>>);

/// Archives a book onto the run's shelf.
struct ArchivesToShelf(std::rc::Rc<Shelf>);

impl Compacts<ArchiveBook> for ArchivesToShelf {
    fn archive(&self, batch: &Batch<'_, Book>) -> Result<(), Defect> {
        self.0.0.borrow_mut().extend(batch.events.iter().map(|(event, _)| (*event).clone()));
        Ok(())
    }
}

fn shelved() -> Model {
    Model::builder("ShelvedBooks")
        .aggregate(Book)
        .policy(|_| OpenNextBook)
        .policy(|_| ArchiveClosedBook)
        .compaction(ArchiveBook, |resources| ArchivesToShelf(resources.shared()))
        .build()
        .unwrap()
}

#[test]
#[story]
fn a_policy_that_compacts_a_closed_book_commits_its_roll_up_and_the_runs_own_archive_keeps_what_it_replaces()
 {
    let closed = BookState { balance: 500, opened: false, closed: true };
    Story::new()
        .given(&january(), [BookEvent::Posted { amount: 500, balance_after: 500 }])
        .when(CloseBook { book_id: "a-1.2026-01", next: "a-1.2026-02" })
        .then(&february(), [BookEvent::BookOpened { brought_forward: 500, balance_after: 500 }])
        .state(&january(), closed.clone())
        .resource::<Shelf>(|shelf| {
            *shelf.0.borrow()
                == [
                    BookEvent::Posted { amount: 500, balance_after: 500 },
                    BookEvent::BookClosed { balance: 500, next: "a-1.2026-02".into() },
                ]
        })
        .check_on(&InMemory::new(shelved()));

    let host = Host::builder(shelved()).build().unwrap();
    host.send(Post { book_id: "a-1.2026-01", amount: 500 }).unwrap();
    host.send(CloseBook { book_id: "a-1.2026-01", next: "a-1.2026-02" }).unwrap();
    block_on(host.settle()).unwrap();
    let kept: Vec<BookEvent> =
        host.events(&january()).unwrap().into_iter().map(|stored| stored.event).collect();
    assert_eq!(kept, [BookEvent::BookArchived { state: closed }]);
    assert_eq!(host.failures(), Vec::new());
}
