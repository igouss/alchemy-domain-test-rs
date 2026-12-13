//! A command that declares two request contexts is proved for any value of
//! each, and the story of a counterexample provides both as one value, their
//! tuple: pasted, it runs and writes itself back as printed.

use super::Tally;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Int, Invariant, Message, Model,
    RequestContext, Story, Symbolic, rule, story,
};
use std::convert::Infallible;

/// Who signs, at what level.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub(crate) struct Signer {
    #[symbolic(range = 0..=10)]
    pub(crate) level: Int,
}

impl RequestContext for Signer {}

/// The level a branch asks of who signs there.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub(crate) struct Branch {
    #[symbolic(range = 0..=10)]
    pub(crate) asks: Int,
}

impl RequestContext for Branch {}

/// How far above what its branch asks the last signer was.
#[derive(Block)]
pub(crate) struct Margins;

/// A signature, by how far above what the branch asks its signer was.
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Signed {
    pub(crate) margin: Int,
}

impl Aggregate for Margins {
    type State = Tally;
    type Event = Signed;
    type Commands = Sign;
    fn evolve(_: Tally, signed: &Signed, _: &Envelope<'_>) -> Tally {
        Tally { seen: signed.margin }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

/// Signs at the branch, whoever signs.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(context = (Signer, Branch))]
pub(crate) struct Sign;

impl Handles<Sign> for Margins {
    fn target(_: &Sign) -> String {
        "one".to_string()
    }
    fn decide(
        _: &Tally,
        _: &Sign,
        cx: &Cx<'_, (Signer, Branch)>,
    ) -> Result<Vec<Signed>, Infallible> {
        let (signer, branch) = cx.context();
        Ok(vec![Signed { margin: signer.level - branch.asks }])
    }
    fn reply(_: &Tally, _: &Sign) {}
}

#[test]
#[story]
fn a_counterexample_provides_the_two_contexts_its_command_declares_as_one_value() {
    let proof = Prove::new(Margins).run();
    let Verdict::Violated(found) = proof.verdict("NonNegative", "Sign").unwrap() else {
        panic!("a signer below what the branch asks breaks the rule\n{proof}")
    };
    let printed: Vec<String> = found.steps.iter().map(ToString::to_string).collect();
    assert_eq!(
        printed,
        [
            ".clock(\"1970-01-01T00:00:00.037Z\")",
            "// from Tally { seen: 37 }, a state the rules allow",
            ".provide((Signer { level: 5 }, Branch { asks: 6 }))",
            ".when(Sign)",
            ".then(&Margins::at(\"one\"), [Signed { margin: -1 }])",
        ],
        "{proof}"
    );
    // Those lines, pasted: Sign does not read the state they start from.
    let pasted = Story::new()
        .clock("1970-01-01T00:00:00.037Z")
        // from Tally { seen: 37 }, a state the rules allow
        .provide((Signer { level: 5 }, Branch { asks: 6 }))
        .when(Sign)
        .then(&Margins::at("one"), [Signed { margin: -1 }]);
    let steps = printed.iter().filter(|line| !line.starts_with("//"));
    let written =
        std::iter::once("Story::new()".to_string()).chain(steps.map(|line| format!("    {line}")));
    assert_eq!(pasted.to_string(), written.collect::<Vec<_>>().join("\n"));
    let model = || InMemory::new(Model::builder("Margins").aggregate(Margins).build().unwrap());
    pasted.check_on(&model());
    let failed = pasted.outcome_on(&model().enforce_invariants()).expect_err("it breaks the rule");
    assert_eq!(
        failed.reason(),
        "When: Sign would leave Margins/one breaking its invariant 'NonNegative'"
    );
}
