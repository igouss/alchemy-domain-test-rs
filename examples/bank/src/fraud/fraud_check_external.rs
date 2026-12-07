use alchemy_domain_test::prelude::*;

/// The external fraud-scoring system: how risky an amount out of an account looks.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Score {
    pub account_id: Str,
    pub amount: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Scored {
    /// From 0 (safe) to 1.
    pub risk: f64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ScoringUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "FraudCheck";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = ScoringUnavailable;
}
