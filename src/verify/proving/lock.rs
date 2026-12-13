//! The rules a prover reads, as a lock file holds them: what each means, and whether the rules
//! now say as much as one locked.

use super::{Comparison, Meaning, Provers};
use crate::verify::RuleId;
use std::collections::BTreeMap;

/// A rule a prover reads: which prover, the rule's name, and what it means.
pub(in crate::verify) struct Reader {
    prover: usize,
    rule: &'static str,
    meaning: String,
}

impl Reader {
    /// What the rule means now.
    pub(in crate::verify) fn meaning(&self) -> &str {
        &self.meaning
    }

    /// Whether the rule, named `name` and locked in `short` with the meaning `locked`, says as
    /// much now: why not, as the lock's failure says it.
    pub(in crate::verify) fn holds_to(
        &self,
        provers: &Provers,
        name: &str,
        short: &str,
        locked: &str,
    ) -> Result<(), String> {
        match provers.provers[self.prover].compare(self.rule, locked) {
            Comparison::Kept => Ok(()),
            Comparison::Weaker { state } => Err(format!(
                "{name} says less than the rule locked in {short}: {state} passes it now, and the locked rule refuses it"
            )),
            Comparison::Unknown(reason) => Err(format!(
                "{name} changed, and is not known to say as much as the rule locked in {short}: {reason}"
            )),
        }
    }
}

/// Each rule a prover reads, by the name a report gives it (the text the
/// file keys it by), and each one a prover cannot read, with why: that one
/// is kept as it is written only.
pub(in crate::verify) fn readings(
    provers: &Provers,
) -> (Vec<(String, Reader)>, BTreeMap<String, String>) {
    let mut read = Vec::new();
    let mut unread = BTreeMap::new();
    for (index, prover) in provers.provers.iter().enumerate() {
        for (rule, meaning) in prover.meanings() {
            let name = RuleId::new(prover.aggregate(), rule).to_string();
            match meaning {
                Meaning::Read(meaning) => {
                    read.push((name, Reader { prover: index, rule, meaning }));
                }
                Meaning::Unread(reason) => {
                    unread.insert(name, reason);
                }
            }
        }
    }
    (read, unread)
}
