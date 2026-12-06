//! Rules as a report, a lock file and [`Verify::require_proved`](super::Verify::require_proved) name them.

use crate::dynamic::Name;
use std::fmt;

/// A rule, by what owns it (an aggregate, or the model for one of the
/// model's rules) and its own name: `Account.NeverOverdrawn`, or
/// `Bank.ATransferCompletes`.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RuleId {
    owner: Name,
    rule: Name,
}

impl RuleId {
    /// The rule `rule` of `owner`: `RuleId::new("Account", "NeverOverdrawn")`.
    pub fn new(owner: impl Into<Name>, rule: impl Into<Name>) -> RuleId {
        RuleId {
            owner: owner.into(),
            rule: rule.into(),
        }
    }

    /// The aggregate that has it, or the model.
    #[must_use]
    pub fn owner(&self) -> &Name {
        &self.owner
    }

    /// Its own name.
    #[must_use]
    pub fn rule(&self) -> &Name {
        &self.rule
    }
}

/// `Owner.Rule`, as a report and a lock file name it.
impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.owner, self.rule)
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

    #[test]
    fn a_rule_reads_as_its_owner_and_name() {
        let rule = RuleId::new("Account", "NeverOverdrawn");
        assert_eq!(rule.to_string(), "Account.NeverOverdrawn");
        assert_eq!(format!("{rule:?}"), "Account.NeverOverdrawn");
        assert_eq!(
            (rule.owner().as_str(), rule.rule().as_str()),
            ("Account", "NeverOverdrawn")
        );
    }

    #[test]
    fn a_rule_is_its_parts_not_its_text() {
        // A name can hold a '.': the two read the same, and are two rules.
        let (left, right) = (RuleId::new("A.b", "c"), RuleId::new("A", "b.c"));
        assert_eq!(left.to_string(), right.to_string());
        assert_ne!(left, right);
    }
}
