//! Closing the books (upstream's Books.test.ts): closing a period's book opens the next and
//! archives it by a compaction; a closed book is removed once it need not be kept.

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct BookState {
    pub balance: i64,
    pub opened: bool,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum BookEvent {
    BookOpened { brought_forward: i64, balance_after: i64 },
    Posted { amount: i64, balance_after: i64 },
    BookClosed { balance: i64, next: String },
    BookArchived { state: BookState },
}

#[derive(Debug)]
pub struct Book;
impl Aggregate for Book {
    const NAME: &'static str = "Book";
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

#[derive(Clone, Debug, PartialEq, Message)]
pub struct OpenBook {
    pub book_id: String,
    pub brought_forward: i64,
}
impl Command for OpenBook {
    const NAME: &'static str = "OpenBook";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}
impl Handles<OpenBook> for Book {
    fn target(command: &OpenBook) -> String {
        command.book_id.clone()
    }
    fn decide(book: &BookState, cmd: &OpenBook, _: &Cx<'_>) -> Result<Vec<BookEvent>, Never> {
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
pub struct BookIsClosed;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Post {
    pub book_id: String,
    pub amount: i64,
}
impl Command for Post {
    const NAME: &'static str = "Post";
    type Rejection = BookIsClosed;
    type Reply = ();
    type Context = ();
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

#[derive(Clone, Debug, PartialEq, Message)]
pub struct CloseBook {
    pub book_id: String,
    pub next: String,
}
impl Command for CloseBook {
    const NAME: &'static str = "CloseBook";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}
impl Handles<CloseBook> for Book {
    fn target(command: &CloseBook) -> String {
        command.book_id.clone()
    }
    fn decide(book: &BookState, cmd: &CloseBook, _: &Cx<'_>) -> Result<Vec<BookEvent>, Never> {
        if book.closed {
            return Ok(vec![]);
        }
        Ok(vec![BookEvent::BookClosed { balance: book.balance, next: cmd.next.clone() }])
    }
    fn reply(_: &BookState, _: &CloseBook) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Lines {
    pub balance: i64,
    pub entries: u32,
    pub closed: bool,
}

#[derive(Debug)]
pub struct Statement;
impl View for Statement {
    const NAME: &'static str = "Statement";
    type State = Lines;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Book>();
    }
}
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
#[derive(Debug)]
pub struct OpenNextBook;
impl Policy for OpenNextBook {
    const NAME: &'static str = "OpenNextBook";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Book>();
    }
}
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
#[derive(Debug)]
pub struct ArchiveBook;
impl Compaction for ArchiveBook {
    const NAME: &'static str = "ArchiveBook";
    type Aggregate = Book;
    fn rollup(book: &BookState, _: &str, _: u64) -> Vec<BookEvent> {
        vec![BookEvent::BookArchived { state: book.clone() }]
    }
}
impl Compacts<ArchiveBook> for ArchiveBook {}

/// Archives a book as it closes.
#[derive(Debug)]
pub struct ArchiveClosedBook;
impl Policy for ArchiveClosedBook {
    const NAME: &'static str = "ArchiveClosedBook";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Book>();
    }
}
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

/// Removes a book.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct DropBook;
impl Rewrite for DropBook {
    const NAME: &'static str = "DropBook";
    type Aggregate = Book;
    const DELETES: bool = true;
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
    InMemory::new(
        Model::builder("KeptBooks")
            .aggregate(Book)
            .view(Statement)
            .policy(|_| OpenNextBook)
            .rewrite::<DropBook>()
            .build()
            .unwrap(),
    )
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
