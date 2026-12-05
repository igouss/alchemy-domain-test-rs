use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scored {
    pub risk: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScoringUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "FraudCheck";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = ScoringUnavailable;
}
