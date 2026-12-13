//! Helpers a user writes over the crate's generic types, each bounded only by what a user can
//! name: a story step over whatever the story carries, a model step that registers any view and
//! any unpaged query, a handler's helper over any `Cx`, and a relation's rule over `Instance`s.

use alchemy_domain_test::context::{Carries, Context};
use alchemy_domain_test::model::{Instance, ModelBuilder, Resources, Services};
use alchemy_domain_test::query::{Answers, Ask, Query, Unpaged};
use alchemy_domain_test::read::Validates;
use alchemy_domain_test::{
    Cx, Exit, InMemory, Int, Message, Model, RequestContext, Story, Timestamp, View, rule, story,
};
use bank_domain::*;
use std::convert::Infallible;

/// Pays `amount` into `account` as the actor the story carries, asks what the account holds, and
/// carries `next` from then on: any reach, any last step, any carrier of a `CurrentActor`. It
/// names `Carries<()>` too, for the query, which declares no request context: a bound on `X`
/// hides the impl every story has of it.
fn pay_in<R, L, X: Carries<CurrentActor> + Carries<()>, T: RequestContext>(
    story: Story<R, L, X>,
    account: &str,
    amount: u32,
    holds: Option<i64>,
    next: T,
) -> Story<R, (), T> {
    story
        .when(DepositMoney { account_id: account.into(), amount: Cents::new(amount) })
        .query(
            Holding,
            ForAccount { account: account.into() },
            Held { balance: holds.map(Into::into) },
        )
        .provide(next)
}

/// Registers `view` and the query `query` that `answers` answers: any view that judges its own
/// reads, and any query answered in one result.
fn with_reads<V: View + Validates<V>, Q: Query<Paging = Unpaged>, H: Answers<Q>>(
    builder: ModelBuilder,
    view: V,
    query: Q,
    answers: impl Fn(&mut Resources) -> H + 'static,
) -> ModelBuilder {
    builder.view(view).query(query, answers)
}

/// Registers `view` with the validator `make` builds afresh each run: any view, whatever guards its
/// reads.
fn with_judged<V: View, H: Validates<V>>(
    builder: ModelBuilder,
    view: V,
    make: impl Fn(&mut Resources) -> H + 'static,
) -> ModelBuilder {
    builder.view(view.validated_by(make))
}

/// When a command is decided, whatever request contexts its `decide` sees.
fn decided_at<X: Context>(cx: &Cx<'_, X>) -> Timestamp {
    cx.now()
}

/// Two accounts a relation is given are two: a rule's helper over its `Instance`s.
fn two_accounts(first: &Instance<'_, Account>, second: &Instance<'_, Account>) -> bool {
    first.id() != second.id()
}

/// What an account holds, as its holder's view folded it.
#[derive(Clone, Debug, PartialEq, Message)]
struct Held {
    balance: Option<Int>,
}

/// One account's balance, read from the model as it stands.
#[derive(Query)]
#[query(input = ForAccount, output = Held)]
struct Holding;

impl Answers<Holding> for Holding {
    fn answer(&self, input: &ForAccount, ask: &Ask<'_>) -> Exit<Held, Infallible> {
        let holder = ask.world().view(AccountHolder, input.account.as_str());
        Exit::Success(Held { balance: holder.map(|holder| holder.balance) })
    }
}

/// The accounts, with the views and the query `with_judged` and `with_reads` register.
fn accounts() -> Model {
    let builder = Model::builder("Accounts").aggregate(Account);
    let builder = with_judged(builder, AccountSummary, |_| AccountSummary);
    with_reads(builder, AccountHolder, Holding, |_| Holding)
        .relation(
            "TwoAccountsAreTwo",
            (Account, Account),
            rule!(|(first, second)| two_accounts(&first, &second)),
        )
        .build()
        .expect("the accounts are well defined")
}

#[test]
#[story]
fn a_story_step_generic_over_what_the_story_carries_runs_as_written() {
    let story = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "sam-1", owner: "sam", tax_id: "tax-sam" })
        .provide(CurrentActor::Customer("kim"))
        .when(OpenAccount { account_id: "kim-1", owner: "kim", tax_id: "tax-kim" })
        .provide(CurrentActor::Customer("sam"));
    let story = pay_in(story, "sam-1", 10, Some(10), CurrentActor::Customer("kim"));
    pay_in(story, "kim-1", 5, Some(5), CurrentActor::System("bank"))
        .check_on(&InMemory::new(accounts()));
}

#[test]
fn a_handlers_helper_over_any_cx_reads_the_clock() {
    let services = Services::default();
    let now = Timestamp::parse("2026-03-01T09:00:00Z").expect("a time");
    let cx = Cx::new(now, "c-1", &services);
    let actor = CurrentActor::Customer("sam".into());
    assert_eq!((decided_at(&cx), decided_at(&cx.with_context::<CurrentActor>(&actor))), (now, now));
}
