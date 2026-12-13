//! Sealed values and the story's vault (upstream's Vault.ts): a value
//! sealed under one subject's key. `decide`, `evolve`, views and
//! projections carry it and cannot read it; the vault opens it where it is
//! served, and shredding a subject's key leaves every copy of what was sealed
//! for them unreadable, without changing a stored event.
//!
//! A story's vault is upstream's `VaultTest`: it encrypts nothing, so the
//! same value always seals the same way, and a story expects it with
//! [`Sealed::in_test`].
//!
//! # Examples
//!
//! A customer's address, sent plain, stored sealed, served until their key
//! is shredded:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use people_domain::{ContactDetails, ContactEvent, CurrentActor, CustomerAddress, OfCustomer, SetAddress, people};
//! use alchemy_domain_test::vault::{Sealed, Vault};
//!
//! #[story]
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let contact = ContactDetails::at("c-1");
//!     Story::new()
//!         .provide(CurrentActor::Customer("c-1"))
//!         .when(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") })
//!         .then(&contact, [ContactEvent::AddressSet { address: Sealed::in_test("c-1", "1 Main St") }])
//!         .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, Some("1 Main St"))
//!         .shred("c-1")
//!         .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, None)
//!         .check_on(&InMemory::new(people()?));
//!
//!     let sealed: Sealed<Str> = Sealed::in_test("c-1", "1 Main St");
//!     assert_eq!(Vault::default().open(&sealed), Some(Str::new("1 Main St")));
//!     Ok(())
//! }
//! ```

use crate::dynamic::Val;
use crate::{Str, Symbolic};
use std::collections::BTreeSet;
use std::fmt;

/// A value sealed under one subject's key (upstream's `Sealed`). It names the
/// subject and holds the value, which only the vault reads: [`Ask::open`]
/// where a query serves it, [`Effects::open`] in a policy or a saga.
///
/// A client sends a value to be sealed with [`Sealed::plain`] in a command,
/// and the runtime seals it as the command arrives, before anything is
/// stored: every value a command holds, in whichever field (a
/// [`Message`](crate::Message) visits them all). An event that holds one
/// still plain, made any other way, is never stored.
///
/// See [the module's example](crate::vault#examples).
///
/// [`Ask::open`]: crate::query::Ask::open
/// [`Effects::open`]: crate::Effects::open
#[derive(Clone)]
pub struct Sealed<T> {
    subject: Str,
    held: Held,
    value: T,
}

/// Two sealed values are equal when they are held alike, for one subject,
/// and hold equal values; in a command's fingerprint, the subject alone
/// counts.
impl<T: PartialEq> PartialEq for Sealed<T> {
    fn eq(&self, other: &Self) -> bool {
        self.subject == other.subject
            && self.held == other.held
            && (self.held == Held::Counted || self.value == other.value)
    }
}

impl<T: Eq> Eq for Sealed<T> {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// Made with [`Sealed::plain`], and not yet through a command.
    Plain,
    /// Sealed by the story's vault, which encrypts nothing.
    Clear,
    /// Counted by its subject alone, in the fingerprint of a command sent
    /// under an id of its caller's (upstream's `Vault.withoutSealed`): a
    /// value sealed afresh on each send never tells two sends apart.
    Counted,
}

impl<T> Sealed<T> {
    /// A value to be sealed for `subject`: plain until a command carries it
    /// into the model, which seals it before anything is stored. The value
    /// is anything that converts into `T`, so a story writes
    /// `Sealed::plain("c-1", "1 Main St")` for a `Sealed<Str>`; where nothing
    /// says what `T` is, name it: `Sealed::<i64>::plain("c-1", 1)`.
    pub fn plain(subject: impl Into<Str>, value: impl Into<T>) -> Self {
        Sealed { subject: subject.into(), held: Held::Plain, value: value.into() }
    }

    /// The value as a story's vault seals it for `subject`, for a story to
    /// expect (upstream's `sealedInTest`). The value converts as
    /// [`plain`](Self::plain)'s does.
    pub fn in_test(subject: impl Into<Str>, value: impl Into<T>) -> Self {
        Sealed { subject: subject.into(), held: Held::Clear, value: value.into() }
    }

    /// Whose key it is sealed under, such as a customer's id.
    #[must_use]
    pub fn subject(&self) -> &Str {
        &self.subject
    }

    /// Whether it is still plain: made with [`plain`](Self::plain), and not yet
    /// through a command.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.held == Held::Plain
    }
}

/// `Sealed { subject: "c-1", plain: .. }`, or `clear` once the story's vault
/// sealed it: that vault encrypts nothing, so a report shows the value.
impl<T: fmt::Debug> fmt::Debug for Sealed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_holding(f, &self.value)
    }
}

impl<T> Sealed<T> {
    fn fmt_holding(&self, f: &mut fmt::Formatter<'_>, value: &dyn fmt::Debug) -> fmt::Result {
        let held = match self.held {
            Held::Plain => "plain",
            Held::Clear => "clear",
            Held::Counted => {
                return f.debug_struct("Sealed").field("subject", &self.subject).finish();
            }
        };
        f.debug_struct("Sealed").field("subject", &self.subject).field(held, value).finish()
    }
}

/// A sealed value in a proof: any subject, and any value, sealed. A proof
/// meets no plain one: the runtime seals what a command carries before
/// `decide` sees it, and never stores an event that holds one, so a state a
/// command leaves holding one is not one its type allows.
impl<T: Symbolic> Symbolic for Sealed<T> {
    fn fresh(name: &str) -> Self {
        Sealed::in_test(Str::fresh(&format!("{name}.subject")), T::fresh(&format!("{name}.value")))
    }
    fn allowed(&self) -> bool {
        self.held == Held::Clear && self.value.allowed()
    }
}

/// What seals the values a command carries to be sealed, as the command
/// arrives: the runtime hands one to [`Message::seal`](crate::Message::seal),
/// and nothing else can make one. See [the module's example](crate::vault#examples).
#[derive(Debug)]
pub struct Seal(Held);

impl Seal {
    pub(crate) fn new() -> Self {
        Seal(Held::Clear)
    }

    /// What makes a command's fingerprint: each value it carries sealed
    /// counts by its subject alone.
    pub(crate) fn counting() -> Self {
        Seal(Held::Counted)
    }
}

/// The story's vault (upstream's `VaultTest`): it seals by keeping the value
/// as it is, and remembers which subjects' keys were shredded.
/// See [the module's example](crate::vault#examples).
#[derive(Clone, Debug, Default)]
pub struct Vault {
    shredded: BTreeSet<String>,
}

impl Vault {
    /// The value inside: `None` once its subject's key is shredded. A value
    /// still plain opens as it is.
    #[must_use]
    pub fn open<T: Clone>(&self, sealed: &Sealed<T>) -> Option<T> {
        match sealed.held {
            Held::Plain => Some(sealed.value.clone()),
            Held::Clear => {
                (!self.is_shredded(sealed.subject.as_str())).then(|| sealed.value.clone())
            }
            // A fingerprint holds nothing to open.
            Held::Counted => None,
        }
    }

    /// Whether a subject's key was shredded.
    #[must_use]
    pub fn is_shredded(&self, subject: &str) -> bool {
        self.shredded.contains(subject)
    }

    /// Remove a subject's key: everything sealed for them stays where it is,
    /// and no longer opens. A subject sealed for again stays shredded, as in
    /// upstream's `VaultTest`.
    pub(crate) fn shred(&mut self, subject: &str) {
        self.shredded.insert(subject.to_string());
    }
}

/// A sealed value is one value: sealing it seals it whole (one already
/// sealed stays as it is), and what it holds is never visited.
impl<T: crate::Message> crate::Message for Sealed<T> {
    fn tag(&self) -> &'static str {
        "Sealed"
    }
    fn seal(&mut self, seal: &mut Seal) {
        self.held = seal.0;
    }
    fn unsealed(&self) -> Option<&str> {
        self.is_plain().then(|| self.subject.as_str())
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_holding(f, &crate::message::value::code(&self.value))
    }
}

/// An event on its way to be stored that holds a value still plain:
/// upstream's `Unsealed` (Vault.ts), a defect of whatever recorded it. A
/// value made with [`Sealed::plain`] is sealed when a command carries it in;
/// one that reaches an event any other way is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unsealed {
    event: String,
    subject: String,
}

impl Unsealed {
    pub(crate) fn check(events: &[Val]) -> Result<(), Unsealed> {
        events.iter().try_for_each(|event| match event.unsealed() {
            Some(subject) => {
                Err(Unsealed { event: event.tag().to_string(), subject: subject.to_string() })
            }
            None => Ok(()),
        })
    }
}

/// As upstream's Story prints the defect (`String(defect)`): its tag, then its message.
impl fmt::Display for Unsealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Unsealed: {} holds a value for {} that was never sealed: seal it with the Vault, or send it in a command",
            self.event, self.subject
        )
    }
}
