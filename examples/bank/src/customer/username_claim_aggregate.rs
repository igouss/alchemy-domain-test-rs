use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::{Aggregate, Block, Envelope, Message, rule};

/// Whether a username is free, or which customer holds it.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum ClaimState {
    /// Nobody holds the username.
    #[default]
    Free,
    /// A customer holds the username: it stays with them.
    Claimed {
        /// The customer who holds it.
        customer_id: String,
    },
}

/// What happened to a username.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum ClaimEvent {
    /// A customer claimed the username as they registered.
    UsernameClaimed {
        /// The customer who claimed it.
        customer_id: String,
    },
}

/// One username, and who holds it. Uniqueness spans every customer, so it
/// has an aggregate of its own, keyed by the username: every registration
/// that asks for a name reads this one instance.
#[derive(Debug, Block)]
pub struct UsernameClaim;

impl Aggregate for UsernameClaim {
    type State = ClaimState;
    type Event = ClaimEvent;
    type Commands = ();

    fn evolve(_: ClaimState, event: &ClaimEvent, _: &Envelope<'_>) -> ClaimState {
        let ClaimEvent::UsernameClaimed { customer_id } = event;
        ClaimState::Claimed { customer_id: customer_id.clone() }
    }

    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "AClaimedNameStaysWithItsHolder",
            rule!(|step| match step.before() {
                ClaimState::Free => true,
                ClaimState::Claimed { customer_id } => matches!(
                    step.after(),
                    ClaimState::Claimed { customer_id: holder } if holder == customer_id
                ),
            }),
        )]
    }
}
