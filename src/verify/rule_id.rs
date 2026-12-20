//! Rules as a report and a lock file name them.

use crate::Block;
use crate::block::Name;
use std::fmt;

/// A rule, by what owns it (an aggregate, or the model for one of the
/// model's rules) and its own name: `Account.NeverOverdrawn`, or
/// `Bank.AnAccountHoldsMoney`; or a driver verification's invariant, by its name alone.
/// See [the module's example](crate::verify#examples).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RuleId {
    owner: Option<Name>,
    rule: Name,
}

impl RuleId {
    /// The rule `rule` of `owner`: `RuleId::new("Account", "NeverOverdrawn")`.
    #[must_use]
    pub fn new(owner: impl Into<Name>, rule: impl Into<Name>) -> RuleId {
        RuleId { owner: Some(owner.into()), rule: rule.into() }
    }

    /// The rule `rule` owned by the [`Block`] `B`: `RuleId::of::<Account>("NeverOverdrawn")`.
    #[must_use]
    pub fn of<B: Block>(rule: impl Into<Name>) -> RuleId {
        RuleId { owner: Some(Name::of_static(B::NAME)), rule: rule.into() }
    }

    /// A driver verification's invariant, which nothing owns: by its name.
    #[must_use]
    pub fn unowned(rule: impl Into<Name>) -> RuleId {
        RuleId { owner: None, rule: rule.into() }
    }

    /// The aggregate that has it, or the model; none for a driver verification's invariant.
    #[must_use]
    pub fn owner(&self) -> Option<&Name> {
        self.owner.as_ref()
    }

    /// Its own name.
    #[must_use]
    pub fn rule(&self) -> &Name {
        &self.rule
    }
}

/// `Owner.Rule`, or a driver's `Rule`, as a report and a lock file name it.
impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.owner {
            Some(owner) => write!(f, "{owner}.{}", self.rule),
            None => write!(f, "{}", self.rule),
        }
    }
}

impl fmt::Debug for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::RuleId;
    use crate::block::Name;

    #[test]
    fn a_rule_reads_as_its_owner_and_name() {
        let rule = RuleId::new("Account", "NeverOverdrawn");
        assert_eq!(rule.to_string(), "Account.NeverOverdrawn");
        assert_eq!(format!("{rule:?}"), "Account.NeverOverdrawn");
        assert_eq!(rule.owner().map(Name::as_str), Some("Account"));
        assert_eq!(rule.rule().as_str(), "NeverOverdrawn");
    }

    #[test]
    fn a_rule_is_its_parts_not_its_text() {
        // A name can hold a '.': the two read the same, and are two rules.
        let (left, right) = (RuleId::new("A.b", "c"), RuleId::new("A", "b.c"));
        assert_eq!(left.to_string(), right.to_string());
        assert_ne!(left, right);
    }
}
