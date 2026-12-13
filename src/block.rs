//! What every block of a model is: named once, by its type; and the streams of its instances.

pub(crate) mod list;
mod name;
mod stream;

pub use name::Name;
pub use stream::{Origin, StreamRef};

/// Implements [`Block`](trait@Block): the block is named after its type,
/// unless `#[block(name = "..")]` gives it another name (a stored name, kept
/// apart from the Rust name). It is for a block whose trait is implemented
/// by hand: an aggregate, a rewrite, a compaction. The derive of a block
/// that only declares (`#[derive(View)]`, `#[derive(Policy)]`, ..) names it
/// itself.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::{Account, AccountEvent, AccountState};
/// /// Replaces an account's history with nothing.
/// #[derive(Debug, Block)]
/// #[block(name = "Forget")]
/// struct ForgetEverything;
///
/// impl Compaction for ForgetEverything {
///     type Aggregate = Account;
///     fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
///         Vec::new()
///     }
/// }
///
/// assert_eq!(ForgetEverything::NAME, "Forget");
/// ```
///
/// A name is a string, never empty:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Debug, Block)]
/// #[block(name = "")]
/// struct Nameless;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Block;

/// A block of a model (an aggregate, a command, a view, a policy, ..): what
/// reports, stores (`Account/a-1`) and the model's problems name it by.
///
/// Every block's derive implements it, naming the block after its type, and
/// [`#[derive(Block)]`](macro@Block) does for a block whose trait is
/// implemented by hand. A decision is not a block of its own name: it is
/// named after the command it decides, as upstream's is.
pub trait Block {
    /// The block's name: its type's, unless its derive says `name = ".."`.
    const NAME: &'static str;
}
