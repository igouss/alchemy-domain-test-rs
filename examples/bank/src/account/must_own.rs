use super::NotOwner;
use crate::CurrentActor;

/// Who may read an account's data: any agent, or the customer who owns the
/// account now. An account no one owns yet reads as empty, so a client can
/// watch for it to appear; someone else's is refused.
///
/// # Errors
/// `NotOwner`, for anyone else.
pub fn must_own(actor: &CurrentActor, owner: Option<&String>) -> Result<(), NotOwner> {
    match (actor, owner) {
        (CurrentActor::Agent(_), _) | (_, None) => Ok(()),
        (CurrentActor::Customer(customer), Some(owner)) if customer == owner => Ok(()),
        _ => Err(NotOwner),
    }
}
