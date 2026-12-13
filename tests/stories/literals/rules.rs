//! The rule case by case, on types of its own: each value a `#[story]`
//! builds equals the one built without it.

use super::{Id, Named};
use alchemy_domain_test::{Int, Redacted, Str, Timestamp, story};
use std::any::type_name_of_val;
use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
struct Point {
    x: i64,
    y: i64,
}

#[derive(Debug, PartialEq)]
struct Wrap<T>(T);

#[derive(Debug, PartialEq)]
enum Actor {
    Customer(String),
}

#[derive(Debug, PartialEq)]
enum Event {
    Opened { id: Id, owner: Option<String>, at: Point },
    Moved { by: i64, count: u32, ratio: f64, flagged: bool, mark: char },
}

#[derive(Debug, PartialEq)]
struct Bag {
    name: String,
    label: &'static str,
    tags: Vec<String>,
    fixed: [String; 2],
    pair: (String, u32),
    counts: Vec<u32>,
    small: u8,
    big: u64,
    single: f32,
    amount: Int,
    debt: Int,
    secret: Redacted<Str>,
    hidden: Redacted<Int>,
    boxed: Box<str>,
    shared: Rc<str>,
    sync: Arc<str>,
    cow: Cow<'static, str>,
}

struct Borrowing<'a> {
    amount: &'a Int,
}

fn plain_bag() -> Bag {
    Bag {
        name: "bag".to_owned(),
        label: "label",
        tags: vec!["a".to_owned(), "b".to_owned()],
        fixed: ["c".to_owned(), "d".to_owned()],
        pair: ("e".to_owned(), 1),
        counts: vec![0, 0, 0],
        small: 5,
        big: 10_000_000_000,
        single: 0.5,
        amount: Int::new(3_000_000_000),
        debt: Int::new(-3_000_000_000),
        secret: Redacted::new(Str::new("123-45-6789")),
        hidden: Redacted::new(Int::new(42)),
        boxed: "box".into(),
        shared: "rc".into(),
        sync: "arc".into(),
        cow: Cow::Borrowed("cow"),
    }
}

fn greeting(name: impl Into<String>) -> String {
    format!("hello {}", name.into())
}

#[test]
#[story]
fn fields_nested_values_variants_and_constructors() {
    let opened = Event::Opened { id: Id("a-1"), owner: Some("sam"), at: Point { x: -5, y: 7 } };
    let plain = Event::Opened {
        id: Id("a-1".to_owned()),
        owner: Some("sam".to_owned()),
        at: Point { x: -5, y: 7 },
    };
    assert_eq!(opened, plain);
}

#[test]
#[story]
fn every_kind_of_field() {
    let bag = Bag {
        name: "bag",
        label: "label",
        tags: vec!["a", "b"],
        fixed: ["c", "d"],
        pair: ("e", 1),
        counts: vec![0; 3],
        small: 5_u8,
        big: 10_000_000_000,
        single: 0.5,
        amount: 3_000_000_000,
        debt: -3_000_000_000,
        secret: "123-45-6789",
        hidden: 42,
        boxed: "box",
        shared: "rc",
        sync: "arc",
        cow: "cow",
    };
    assert_eq!(bag, plain_bag());
    let borrowing = Borrowing { amount: &100 };
    assert_eq!(*borrowing.amount, Int::new(100));
}

#[test]
#[story]
fn vec_by_its_path() {
    let bag = Bag { tags: std::vec!["a", "b"], counts: std::vec![0; 3], ..plain_bag() };
    assert_eq!(bag, plain_bag());
}

#[test]
#[story]
fn constructors_anywhere_and_function_arguments_left_alone() {
    let actor = Some(Actor::Customer("sam"));
    assert_eq!(actor, Some(Actor::Customer("sam".to_owned())));
    assert_eq!(Wrap::<String>("x"), Wrap("x".to_owned()));
    assert_eq!(greeting("sam"), "hello sam");
    let unchanged: Vec<u8> = vec![1, 2];
    assert_eq!(unchanged.len(), 2);
}

#[test]
#[story]
fn variables_and_expressions_beside_literals() {
    let n: i64 = 40;
    let moved = Event::Moved { by: n + 2, count: 3, ratio: 1.5, flagged: true, mark: 'x' };
    assert_eq!(moved, Event::Moved { by: 42, count: 3, ratio: 1.5, flagged: true, mark: 'x' });
    let base = Point { x: 1, y: 2 };
    let updated = Point { x: 10, ..base };
    assert_eq!(updated, Point { x: 10, y: 2 });
}

#[test]
#[story]
fn patterns_are_left_as_written() {
    let point = Point { x: 1, y: 2 };
    let described = match point {
        Point { x: 1, y } if point == (Point { x: 1, y: 2 }) => y,
        Point { x: 0, .. } => {
            if point.y > 0 {
                0
            } else {
                -1
            }
        }
        Point { x: -3, y: 4 } => {
            let made = Point { x: 3, y: 4 };
            made.x
        }
        _ => 9,
    };
    assert_eq!(described, 2);
    let Point { x: 1, y } = point else {
        panic!("not at x 1");
    };
    assert_eq!(y, 2);
    assert!(matches!(point, Point { x: 1, .. }));
    let mut points = vec![Point { x: 5, y: 0 }];
    while let Some(Point { x: 5, .. }) = points.pop() {}
    assert_eq!(format!("{}", 5), "5");
}

#[test]
#[story]
fn const_contexts_are_left_as_written() {
    struct Size(usize);
    struct Buffer<const N: usize>;
    impl<const N: usize> Buffer<N> {
        const LEN: usize = N;
    }
    #[repr(usize)]
    enum Code {
        Only = Size(7).0,
    }
    const LEN: usize = Size(2).0;
    static ORIGIN: Point = Point { x: 0, y: 0 };
    let buffer: [u8; Size(3).0] = [0; Size(3).0];
    let block = const { Size(4).0 };
    let sized = Buffer::<{ Size(5).0 }>::LEN;
    assert_eq!([LEN, buffer.len(), block, sized, Code::Only as usize], [2, 3, 4, 5, 7]);
    assert_eq!(ORIGIN, Point::default());
}

#[test]
#[story]
fn closures_nested_items_and_every_kind_of_block() {
    fn inner(early: bool) -> Named {
        if early {
            return Named { name: "early", x: 0 };
        }
        Named { name: "inner", x: 1 }
    }
    struct Local {
        label: String,
    }
    impl Local {
        fn new() -> Local {
            Local { label: "local" }
        }
    }
    macro_rules! at {
        ($x:expr) => {
            Point { x: $x, y: 0 }
        };
    }
    let make = |x: i64| Point { x, y: 3 };
    let raw = Named { name: r"raw", x: 2 };
    let hashes = Named { name: r#"ha"sh"#, x: 3 };
    let n = 0_i64;
    let labelled = 'out: {
        if n == 0 {
            break 'out Named { name: "label", x: 4 };
        }
        Named { name: "late", x: 5 }
    };
    let mut tries = 0;
    let looped = loop {
        tries += 1;
        if tries == 2 {
            break Named { name: "looped", x: tries };
        }
    };
    let picked = match n {
        0 => {
            if n == 0 {
                Named { name: "zero", x: 0 }
            } else {
                Named { name: "other", x: 1 }
            }
        }
        _ => Named { name: "many", x: -1 },
    };
    assert_eq!((inner(true).name, inner(false).name), ("early".to_owned(), "inner".to_owned()));
    assert_eq!(Local::new().label, "local");
    assert_eq!((make(1), at!(4).x), (Point { x: 1, y: 3 }, 4));
    assert_eq!((raw.name, hashes.name, labelled.x), ("raw".to_owned(), "ha\"sh".to_owned(), 4));
    assert_eq!((picked.name, looped.x), ("zero".to_owned(), 2));
}

#[derive(Debug, PartialEq)]
struct Stamped {
    name: Str,
    at: Timestamp,
    on: Timestamp,
}

#[test]
#[story]
fn a_str_and_a_time_from_its_rfc_3339_text_or_a_date() {
    let stamped = Stamped { name: "sam", at: "2026-01-02T09:00:00Z", on: "2026-01-02" };
    assert_eq!(
        stamped,
        Stamped {
            name: Str::new("sam"),
            at: Timestamp::from_millis(1_767_344_400_000),
            on: Timestamp::from_millis(1_767_312_000_000),
        }
    );
}

struct Listing<'a> {
    names: &'a [String],
    rows: Vec<[String; 2]>,
}

#[test]
#[story]
fn an_array_behind_a_reference_or_in_a_vec_stays_an_array() {
    let listing = Listing { names: &["a", "b"], rows: vec![["c", "d"]] };
    assert_eq!(listing.names, ["a".to_owned(), "b".to_owned()]);
    assert_eq!(listing.rows, vec![["c".to_owned(), "d".to_owned()]]);
}

#[test]
#[story]
fn a_suffixed_literal_keeps_the_type_its_suffix_says() {
    let (byte, ratio) = (Wrap(5_u8), Wrap(0.5_f32));
    let types = (type_name_of_val(&byte.0), type_name_of_val(&ratio.0));
    assert_eq!(types, ("u8", "f32"));
    assert_eq!(format!("{byte:?} {ratio:?}"), "Wrap(5) Wrap(0.5)");
}
