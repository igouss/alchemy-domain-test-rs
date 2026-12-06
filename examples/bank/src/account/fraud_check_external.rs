use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Score {
    pub account_id: Str,
    pub amount: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Scored {
    pub risk: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ScoringUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "FraudCheck";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = ScoringUnavailable;
}
