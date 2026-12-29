//! A message's tag, as `#[derive(Message)]` writes it: what reports name it by;
//! its code; and its visit of every field for a sealed value still plain.

use alchemy_domain_test::message::Variants;
use alchemy_domain_test::{Message, Redacted};

use alchemy_domain_test::story;
use alchemy_domain_test::variants;
use alchemy_domain_test::vault::Sealed;
use std::collections::BTreeMap;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
struct DepositMoney {
    amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Opened;

#[derive(Clone, Debug, PartialEq, Message)]
struct Wrapped<T>(T);

#[derive(Clone, Debug, PartialEq, Message)]
enum AccountEvent {
    Opened,
    Deposited { amount: i64 },
    Moved(i64, i64),
    r#Renamed,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum Either<L, R> {
    Left(L),
    Right(R),
}

/// An enum with no variant is a message too.
#[derive(Clone, Debug, PartialEq, Message)]
enum Nothing {}

const _: () = {
    const fn message<M: Message>() {}
    message::<Nothing>();
};

#[test]
fn a_struct_is_tagged_with_its_name() {
    assert_eq!(DepositMoney { amount: 5 }.tag(), "DepositMoney");
    assert_eq!(Opened.tag(), "Opened");
    assert_eq!(Wrapped(1_i64).tag(), "Wrapped");
}

#[test]
fn an_enum_is_tagged_with_its_variant() {
    assert_eq!(AccountEvent::Opened.tag(), "Opened");
    assert_eq!(AccountEvent::Deposited { amount: 5 }.tag(), "Deposited");
    assert_eq!(AccountEvent::Moved(1, 2).tag(), "Moved");
    assert_eq!(AccountEvent::r#Renamed.tag(), "Renamed");
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Typed {
    r#type: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum Bare {
    Braced {},
    Called(),
}

#[derive(Clone, Debug, PartialEq, Message)]
#[message(transparent, tag = "Shown")]
struct Transparent<T> {
    value: T,
}

#[test]
fn a_message_is_written_as_the_code_that_builds_it() {
    fn code(message: &impl Message) -> String {
        std::fmt::from_fn(|f| message.fmt_code(f)).to_string()
    }
    assert_eq!(code(&DepositMoney { amount: 5 }), "DepositMoney { amount: 5 }");
    assert_eq!(code(&Opened), "Opened");
    assert_eq!(code(&AccountEvent::Moved(1, 2)), "AccountEvent::Moved(1, 2)");
    assert_eq!(code(&AccountEvent::r#Renamed), "AccountEvent::r#Renamed");
    assert_eq!(
        code(&TrialEvent::Started { email: "a".into() }),
        r#"TrialEvent::Started { email: "a" }"#
    );
    assert_eq!(code(&Typed { r#type: 1 }), "Typed { r#type: 1 }");
    assert_eq!(
        (code(&Bare::Braced {}), code(&Bare::Called())),
        ("Bare::Braced {}".into(), "Bare::Called()".into())
    );
    let deposited = AccountEvent::Deposited { amount: 5 };
    let nested = Wrapped(Some(vec![Either::<AccountEvent, i64>::Left(deposited.clone())]));
    assert_eq!(
        code(&nested),
        "Wrapped(Some([Either::Left(AccountEvent::Deposited { amount: 5 })]))"
    );
    assert_eq!(code(&(Ok::<_, Opened>(TrialEvent::Converted),)), "(Ok(TrialEvent::Converted),)");
    assert_eq!(code(&BTreeMap::<&str, AccountEvent>::new()), "BTreeMap::new()");
    assert_eq!(
        code(&BTreeMap::from([("a", deposited.clone())])),
        r#"BTreeMap::from([("a", AccountEvent::Deposited { amount: 5 })])"#
    );
    assert_eq!(code(&Wrapped(Redacted::new(deposited.clone()))), "Wrapped(<redacted>)");
    assert_eq!(
        code(&Transparent { value: deposited.clone() }),
        "AccountEvent::Deposited { amount: 5 }"
    );
    assert_eq!(
        format!("{:#?}", std::fmt::from_fn(|f| Wrapped(deposited.clone()).fmt_code(f))),
        "Wrapped(\n    AccountEvent::Deposited {\n        amount: 5,\n    },\n)"
    );
}

#[test]
fn an_enum_lists_the_name_and_tag_of_each_variant() {
    assert_eq!(
        AccountEvent::VARIANTS,
        [
            ("Opened", "Opened"),
            ("Deposited", "Deposited"),
            ("Moved", "Moved"),
            ("Renamed", "Renamed"),
        ]
    );
    assert_eq!(Nothing::VARIANTS, [] as [(&str, &str); 0]);
    assert_eq!(<Either<i64, String>>::VARIANTS, [("Left", "Left"), ("Right", "Right")]);
}

#[derive(Clone, Debug, PartialEq, Message)]
#[message(tag = "MoneyDeposited")]
struct Deposit {
    amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum TrialEvent {
    #[message(tag = "TrialStarted")]
    Started {
        email: String,
    },
    Converted,
    #[message(tag = "TrialExpired")]
    r#Expired(i64),
}

#[test]
fn a_tag_given_apart_from_the_name_is_the_tag_and_variants_name_the_variant() {
    const ENDS: Variants<TrialEvent> = variants![TrialEvent::r#Expired, TrialEvent::Started];
    assert_eq!(Deposit { amount: 5 }.tag(), "MoneyDeposited");
    assert_eq!(Transparent { value: 5 }.tag(), "Shown");
    assert_eq!(TrialEvent::Started { email: String::new() }.tag(), "TrialStarted");
    assert_eq!(TrialEvent::Converted.tag(), "Converted");
    assert_eq!(TrialEvent::r#Expired(1).tag(), "TrialExpired");
    assert_eq!(
        TrialEvent::VARIANTS,
        [("Started", "TrialStarted"), ("Converted", "Converted"), ("Expired", "TrialExpired")]
    );
    assert_eq!(
        ENDS.tags().into_iter().flatten().collect::<Vec<_>>(),
        ["TrialStarted", "TrialExpired"]
    );
    assert_eq!(format!("{ENDS:?}"), r#"Variants(["TrialStarted", "TrialExpired"])"#);
}

#[test]
fn variants_named_by_any_path_hold_the_tags_their_events_carry() {
    const SOME: Variants<AccountEvent> = variants![
        AccountEvent::Deposited,
        crate::messages::AccountEvent::Moved,
        self::AccountEvent::r#Renamed,
    ];
    let tags: Vec<&str> = SOME.tags().into_iter().flatten().collect();
    let events =
        [AccountEvent::Deposited { amount: 5 }, AccountEvent::Moved(1, 2), AccountEvent::r#Renamed];
    assert_eq!(tags, events.iter().map(Message::tag).collect::<Vec<_>>());
    assert!(Variants::<AccountEvent>::ALL.tags().is_none());
}

#[test]
#[story]
fn a_generic_enum_is_tagged_and_named_as_any_other() {
    const RIGHT: Variants<Either<i64, String>> = variants![Either::Right];
    let event: Either<i64, String> = Either::Right("paid");
    assert_eq!(Either::<i64, String>::Left(1).tag(), "Left");
    assert_eq!(event.tag(), "Right");
    assert_eq!(RIGHT.tags().into_iter().flatten().collect::<Vec<_>>(), [event.tag()]);
}

#[test]
fn library_types_are_tagged_by_their_type_or_variant() {
    assert_eq!(String::from("paid").tag(), "String");
    assert_eq!(().tag(), "()");
    assert_eq!(Some(1_i64).tag(), "Some");
    assert_eq!(None::<i64>.tag(), "None");
    assert_eq!(Ok::<i64, Infallible>(1).tag(), "Ok");
    assert_eq!(vec![1_i64].tag(), "Vec");

    assert_eq!(BTreeMap::<String, i64>::new().tag(), "BTreeMap");
    assert_eq!((1_i64, true).tag(), "tuple");
    assert_eq!(Redacted::new(AccountEvent::Opened).tag(), "Opened");
}

/// A generic message whose sealed values sit at every depth.
#[derive(Clone, Debug, PartialEq, Message)]
struct Holder<T> {
    first: Option<Sealed<String>>,
    nested: Vec<Wrapped<T>>,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum Held {
    Nothing,
    Named { at: i64, value: Sealed<i64> },
    Tuple(i64, Box<Held>),
    Grouped(Result<Group, Infallible>),
}

/// A redacted value and a map of values.
type Group = (Redacted<Sealed<i64>>, BTreeMap<String, Sealed<i64>>);

fn plain(subject: &str) -> Sealed<i64> {
    Sealed::plain(subject, 1)
}

fn sealed(subject: &str) -> Sealed<i64> {
    Sealed::in_test(subject, 1)
}

#[test]
fn a_message_names_the_subject_of_its_first_plain_value_in_any_field() {
    assert_eq!(plain("a").unsealed(), Some("a"));
    assert_eq!(sealed("a").unsealed(), None);
    // A struct asks its fields in order; a tuple struct, an Option, a Vec and a generic one each ask theirs.
    let holder = Holder {
        first: Some(Sealed::in_test("a", String::new())),
        nested: vec![Wrapped(sealed("b")), Wrapped(plain("c")), Wrapped(plain("d"))],
    };
    assert_eq!(holder.unsealed(), Some("c"));
    let holder = Holder { first: Some(Sealed::plain("a", String::new())), ..holder };
    assert_eq!(holder.unsealed(), Some("a"));
    let none: Holder<Sealed<i64>> = Holder { first: None, nested: vec![Wrapped(sealed("b"))] };
    assert_eq!(none.unsealed(), None);
    // An enum asks the fields of the variant it is: named, tuple, nested.
    assert_eq!(Held::Nothing.unsealed(), None);
    assert_eq!(Held::Named { at: 1, value: plain("e") }.unsealed(), Some("e"));
    assert_eq!(Held::Named { at: 1, value: sealed("e") }.unsealed(), None);
    assert_eq!(Transparent { value: plain("e") }.unsealed(), Some("e"));
    let deep = Held::Tuple(1, Box::new(Held::Named { at: 2, value: plain("f") }));
    assert_eq!(deep.unsealed(), Some("f"));
    // A redaction, a result, a tuple and a map's values are visited too.
    let grouped = |redacted, mapped| {
        Held::Grouped(Ok((Redacted::new(redacted), BTreeMap::from([("k".to_string(), mapped)]))))
    };
    assert_eq!(grouped(plain("g"), plain("h")).unsealed(), Some("g"));
    assert_eq!(grouped(sealed("g"), plain("h")).unsealed(), Some("h"));
    assert_eq!(grouped(sealed("g"), sealed("h")).unsealed(), None);
    assert_eq!(DepositMoney { amount: 5 }.unsealed(), None);
    assert_eq!(Opened.unsealed(), None);
}
