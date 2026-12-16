use alchemy_domain_test::Message;
use alchemy_domain_test::saga::Operation;

/// The external fraud-scoring system: how risky an amount out of an account looks.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Score {
    /// The account the money left.
    pub account_id: String,
    /// How much left it that day, in cents: the total that crossed `REVIEW_THRESHOLD`.
    pub amount: i64,
}

/// How risky the fraud-scoring system judged the money out.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Scored {
    /// From 0 (safe) to 1.
    pub risk: f64,
}

/// The fraud-scoring system could not score: the account is left as it is.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ScoringUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "FraudCheck";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = ScoringUnavailable;
}
