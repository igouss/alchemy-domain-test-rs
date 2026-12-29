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
//!     let sealed: Sealed<String> = Sealed::in_test("c-1", "1 Main St");
//!     assert_eq!(Vault::default().open(&sealed), Some("1 Main St".to_string()));
//!     Ok(())
//! }
//! ```

use crate::block::Name;
use crate::dynamic::Val;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A value was to be sealed for a subject whose key was shredded
/// (upstream's `SubjectShredded`, Vault.ts): nothing is sealed or stored.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::vault::{Sealed, SubjectShredded, Vault};
///
/// let mut vault = Vault::default();
/// let first: Sealed<&str> = vault.seal("c-1", "1 Main St").unwrap();
/// vault.shred("c-1");
/// assert_eq!(vault.open(&first), None);
///
/// let err: SubjectShredded = vault.seal::<&str>("c-1", "2 Elm St").unwrap_err();
/// assert_eq!(err.subject(), "c-1");
///
/// vault.shred_for_reuse("c-1");
/// let again: Sealed<&str> = vault.seal("c-1", "2 Elm St").unwrap();
/// assert_eq!(vault.open(&first), None);
/// assert_eq!(vault.open(&again), Some("2 Elm St"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SubjectShredded {
    /// The subject whose key was shredded.
    pub subject: String,
}

impl SubjectShredded {
    /// The subject whose key was shredded.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }
}

impl fmt::Display for SubjectShredded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SubjectShredded: {} was shredded, and nothing is sealed for a shredded subject: shred with {{ reuse: true }} when the subject may come back",
            self.subject
        )
    }
}

impl std::error::Error for SubjectShredded {}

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
/// Two sealed values are equal when they are held alike, for one subject,
/// and hold equal values. In a command's fingerprint, plain values are bound
/// to their plaintext and subject key generation, whereas already-sealed
/// values count by their subject alone.
///
/// See [the module's example](crate::vault#examples).
///
/// [`Ask::open`]: crate::query::Ask::open
/// [`Effects::open`]: crate::Effects::open
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sealed<T> {
    subject: String,
    state: SealedState<T>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SealedState<T> {
    /// Made with [`Sealed::plain`], and not yet through a command.
    Plain(T),
    /// Sealed by the story's vault, which encrypts nothing.
    Clear { generation: u64, value: T },
    /// Fingerprint form of a plain value: bound to its plaintext and subject
    /// key generation so retries with changed text or after `shred_for_reuse`
    /// fail with `CommandIdReused`.
    Fingerprinted { generation: u64, value: T },
    /// Counted by its subject alone, in the fingerprint of an already-sealed
    /// value sent under an id of its caller's (upstream's `Vault.commandFingerprint`).
    Counted,
}

impl<T> Sealed<T> {
    /// A value to be sealed for `subject`: plain until a command carries it
    /// into the model, which seals it before anything is stored. The value
    /// is anything that converts into `T`, so a story writes
    /// `Sealed::plain("c-1", "1 Main St")` for a `Sealed<String>`; where nothing
    /// says what `T` is, name it: `Sealed::<i64>::plain("c-1", 1)`.
    #[must_use]
    pub fn plain(subject: impl Into<String>, value: impl Into<T>) -> Self {
        Sealed { subject: subject.into(), state: SealedState::Plain(value.into()) }
    }

    /// The value as a story's vault seals it for `subject`, for a story to
    /// expect (upstream's `sealedInTest`). The value converts as
    /// [`plain`](Self::plain)'s does.
    #[must_use]
    pub fn in_test(subject: impl Into<String>, value: impl Into<T>) -> Self {
        Sealed {
            subject: subject.into(),
            state: SealedState::Clear { generation: 0, value: value.into() },
        }
    }

    /// The same sealed value after its subject was shredded for reuse `times`
    /// times, for a story to expect after [`Story::shred_for_reuse`](crate::Story::shred_for_reuse).
    #[must_use]
    pub fn reused(mut self, times: u64) -> Self {
        if let SealedState::Clear { generation, .. } = &mut self.state {
            *generation = times;
        }
        self
    }

    /// Whose key it is sealed under, such as a customer's id.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Whether it is still plain: made with [`plain`](Self::plain), and not yet
    /// through a command.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        matches!(self.state, SealedState::Plain(_))
    }
}

/// `Sealed { subject: "c-1", plain: .. }`, or `clear` once the story's vault
/// sealed it: that vault encrypts nothing, so a report shows the value.
impl<T: fmt::Debug> fmt::Debug for Sealed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_holding(f, |out, held, value| {
            out.field(held, value);
        })
    }
}

impl<T> Sealed<T> {
    fn fmt_holding(
        &self,
        f: &mut fmt::Formatter<'_>,
        format: impl FnOnce(&mut fmt::DebugStruct<'_, '_>, &str, &T),
    ) -> fmt::Result {
        let mut out = f.debug_struct("Sealed");
        out.field("subject", &self.subject);
        match &self.state {
            SealedState::Plain(value) => format(&mut out, "plain", value),
            SealedState::Clear { generation, value } => {
                format(&mut out, "clear", value);
                if *generation > 0 {
                    out.field("reused", generation);
                }
            }
            SealedState::Fingerprinted { generation, value } => {
                format(&mut out, "plain", value);
                if *generation > 0 {
                    out.field("reused", generation);
                }
            }
            SealedState::Counted => {}
        }
        out.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SealMode {
    Clear,
    Counted,
}

/// What seals the values a command carries to be sealed, as the command
/// arrives: the runtime hands one to [`Message::seal`](crate::Message::seal),
/// and nothing else can make one. See [the module's example](crate::vault#examples).
#[derive(Debug)]
pub struct Seal {
    mode: SealMode,
    vault: Option<Vault>,
    subjects: Vec<String>,
    shredded: Option<SubjectShredded>,
}

impl Seal {
    pub(crate) fn new() -> Self {
        Seal { mode: SealMode::Clear, vault: None, subjects: Vec::new(), shredded: None }
    }

    pub(crate) fn in_vault(vault: &Vault) -> Self {
        Seal {
            mode: SealMode::Clear,
            vault: Some(vault.clone()),
            subjects: Vec::new(),
            shredded: None,
        }
    }

    pub(crate) fn counting_in(vault: &Vault) -> Self {
        Seal {
            mode: SealMode::Counted,
            vault: Some(vault.clone()),
            subjects: Vec::new(),
            shredded: None,
        }
    }

    pub(crate) fn finish(self) -> (Vec<String>, Result<(), SubjectShredded>) {
        let result = self.shredded.map_or(Ok(()), Err);
        (self.subjects, result)
    }

    fn note_plain(&mut self, subject: &str) -> u64 {
        if let Some(vault) = &self.vault {
            self.subjects.push(subject.to_string());
            if vault.is_shredded(subject) && self.shredded.is_none() {
                self.shredded = Some(SubjectShredded { subject: subject.to_string() });
            }
            vault.generation(subject)
        } else {
            0
        }
    }
}

/// The story's vault (upstream's `VaultTest`): it seals by keeping the value
/// as it is, and remembers which subjects' keys were shredded.
/// See [the module's example](crate::vault#examples).
#[derive(Clone, Debug, Default)]
pub struct Vault {
    shredded: BTreeSet<String>,
    reuses: BTreeMap<String, u64>,
}

impl Vault {
    fn generation(&self, subject: &str) -> u64 {
        self.reuses.get(subject).copied().unwrap_or(0)
    }

    /// Seal a value for `subject` under its current key generation.
    ///
    /// # Errors
    /// [`SubjectShredded`] when the subject's key was shredded and not shredded for reuse.
    pub fn seal<T>(
        &self,
        subject: impl Into<String>,
        value: impl Into<T>,
    ) -> Result<Sealed<T>, SubjectShredded> {
        let subject = subject.into();
        if self.is_shredded(&subject) {
            return Err(SubjectShredded { subject });
        }
        let generation = self.generation(&subject);
        Ok(Sealed { subject, state: SealedState::Clear { generation, value: value.into() } })
    }

    /// The value inside: `None` once its subject's key is shredded or rotated
    /// by [`shred_for_reuse`](Self::shred_for_reuse). A value still plain opens as it is.
    #[must_use]
    pub fn open<T: Clone>(&self, sealed: &Sealed<T>) -> Option<T> {
        match &sealed.state {
            SealedState::Plain(value) => Some(value.clone()),
            SealedState::Clear { generation, value } => (!self
                .is_shredded(sealed.subject.as_str())
                && self.generation(sealed.subject.as_str()) == *generation)
                .then(|| value.clone()),
            // A fingerprint holds nothing to open.
            SealedState::Fingerprinted { .. } | SealedState::Counted => None,
        }
    }

    /// Whether a subject's key was shredded.
    #[must_use]
    pub fn is_shredded(&self, subject: &str) -> bool {
        self.shredded.contains(subject)
    }

    /// Remove a subject's key: everything sealed for them stays where it is,
    /// and no longer opens. A shredded subject stays shredded until
    /// [`shred_for_reuse`](Self::shred_for_reuse) is called.
    pub fn shred(&mut self, subject: &str) {
        self.shredded.insert(subject.to_string());
    }

    /// Remove a subject's key and allow sealing for them again under a new
    /// key generation: what was sealed before stays unreadable.
    pub fn shred_for_reuse(&mut self, subject: &str) {
        self.shredded.remove(subject);
        *self.reuses.entry(subject.to_string()).or_insert(0) += 1;
    }
}

impl<T> SealedState<T> {
    fn seal(self, mode: SealMode, seal: &mut Seal, subject: &str) -> Self {
        match mode {
            SealMode::Counted => match self {
                SealedState::Plain(value) => {
                    let generation = seal.note_plain(subject);
                    SealedState::Fingerprinted { generation, value }
                }
                SealedState::Fingerprinted { generation, value } => {
                    SealedState::Fingerprinted { generation, value }
                }
                SealedState::Clear { .. } | SealedState::Counted => SealedState::Counted,
            },
            SealMode::Clear => match self {
                SealedState::Plain(value) => {
                    let generation = seal.note_plain(subject);
                    SealedState::Clear { generation, value }
                }
                SealedState::Clear { generation, value } => {
                    SealedState::Clear { generation, value }
                }
                SealedState::Fingerprinted { .. } | SealedState::Counted => SealedState::Counted,
            },
        }
    }
}

/// A sealed value is one value: sealing it seals it whole (one already
/// sealed stays as it is), and what it holds is never visited.
impl<T: crate::Message> crate::Message for Sealed<T> {
    fn tag(&self) -> &'static str {
        "Sealed"
    }
    fn seal(&mut self, seal: &mut Seal) {
        let state = std::mem::replace(&mut self.state, SealedState::Counted);
        self.state = state.seal(seal.mode, seal, self.subject.as_str());
    }
    fn unsealed(&self) -> Option<&str> {
        self.is_plain().then_some(self.subject.as_str())
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.state {
            SealedState::Plain(value) => {
                write!(
                    f,
                    "Sealed::plain({:?}, {})",
                    self.subject,
                    crate::message::value::code(value)
                )
            }
            SealedState::Clear { generation: 0, value }
            | SealedState::Fingerprinted { generation: 0, value } => {
                write!(
                    f,
                    "Sealed::in_test({:?}, {})",
                    self.subject,
                    crate::message::value::code(value)
                )
            }
            SealedState::Clear { generation, value }
            | SealedState::Fingerprinted { generation, value } => {
                write!(
                    f,
                    "Sealed::in_test({:?}, {}).reused({generation})",
                    self.subject,
                    crate::message::value::code(value)
                )
            }
            SealedState::Counted => write!(f, "Sealed::in_test({:?}, ())", self.subject),
        }
    }
}

/// An event on its way to be stored that holds a value still plain:
/// upstream's `Unsealed` (Vault.ts), a defect of whatever recorded it. A
/// value made with [`Sealed::plain`] is sealed when a command carries it in;
/// one that reaches an event any other way is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unsealed {
    event: Name,
    subject: String,
}

impl Unsealed {
    pub(crate) fn check(events: &[Val]) -> Result<(), Unsealed> {
        events.iter().try_for_each(|event| match event.unsealed() {
            Some(subject) => {
                Err(Unsealed { event: Name::new(event.tag()), subject: subject.to_string() })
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
