//! Sealed values in a proof: the bank's `ContactDetails` (`examples/bank`)
//! reads whose key an address is sealed under, never the address, and is
//! proved in the search; one that takes an address sealed for someone else
//! is shown the command that does.

use super::rule_standing;
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Cx, Envelope, Handles, InMemory, Model, Verify, act, rule, story,
};
use bank_domain::{
    Contact, ContactDetails, ContactEvent, CurrentActor, NotYourAddress, SetAddress,
};

/// The bank's contact details, but for the check that the address is
/// sealed under the customer's own key.
#[derive(Block)]
pub(crate) struct Lax;

impl Aggregate for Lax {
    type State = Contact;
    type Event = ContactEvent;
    type Commands = SetAddress;

    fn evolve(_: Contact, event: &ContactEvent, _: &Envelope<'_>) -> Contact {
        let ContactEvent::AddressSet { address } = event;
        Contact { address: Some(address.clone()) }
    }

    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "AnAddressIsSealedForItsCustomer",
            rule!(|step| {
                match (&step.after().address, step.command::<SetAddress>()) {
                    (Some(address), Some(set)) => set.customer_id == *address.subject(),
                    _ => true,
                }
            }),
        )]
    }
}

impl Handles<SetAddress> for Lax {
    fn target(command: &SetAddress) -> String {
        command.customer_id.to_string()
    }
    fn decide(
        _: &Contact,
        command: &SetAddress,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<ContactEvent>, NotYourAddress> {
        if let CurrentActor::Customer(caller) = cx.context()
            && *caller != command.customer_id
        {
            return Err(NotYourAddress);
        }
        Ok(vec![ContactEvent::AddressSet { address: command.address.clone() }])
    }
    fn reply(_: &Contact, _: &SetAddress) {}
}

/// The text after `field: ` in `text`, up to the closing quote.
fn quoted<'a>(text: &'a str, field: &str) -> &'a str {
    let (_, rest) =
        text.split_once(&format!("{field}: \"")).unwrap_or_else(|| panic!("no {field} in {text}"));
    rest.split_once('"').map_or(rest, |(value, _)| value)
}

/// Upstream: Sealed.test.ts "a model with sealed fields is verified: its rules read the subject,
/// never the value", on the bank's contact details (cloudflare-domain Bank.verify.test.ts:
/// `ContactDetails.AnAddressIsSealedForItsCustomer` is proved)
#[test]
#[story]
fn the_contact_details_are_proved_in_the_search() {
    let model = InMemory::new(Model::builder("Bank").aggregate(ContactDetails).build().unwrap());
    let report = Verify::new(&model)
        .provide(CurrentActor::Customer("c-1"))
        .commands([
            act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") }),
            act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-2", "2 Side St") }),
        ])
        .walks(5, 6)
        .prove(Prove::new(ContactDetails))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let id = RuleId::new("ContactDetails", "AnAddressIsSealedForItsCustomer");
    assert_eq!(rule_standing(&report, &id), Standing::Proved, "{report}");
    assert_snapshot!("the_contact_details_are_proved_in_the_search", report.to_string());
}

/// Upstream: Sealed.test.ts "an aggregate that takes a name sealed for someone else is shown the
/// command"
#[test]
fn an_address_sealed_for_someone_else_is_shown_the_command() {
    let kept = Prove::new(ContactDetails).run();
    let verdict = kept.verdict("AnAddressIsSealedForItsCustomer", "SetAddress");
    assert!(verdict.is_some_and(Verdict::is_proved), "{kept}");
    let lax = Prove::new(Lax).run();
    let Some(Verdict::Violated(found)) =
        lax.verdict("AnAddressIsSealedForItsCustomer", "SetAddress")
    else {
        panic!("{lax}")
    };
    // The address is sealed for one customer, and set for another.
    let (customer, subject) =
        (quoted(&found.command, "customer_id"), quoted(&found.command, "subject"));
    assert_ne!(customer, subject, "{lax}");
    assert!(found.after.contains(&format!("subject: \"{subject}\"")), "{lax}");
}
