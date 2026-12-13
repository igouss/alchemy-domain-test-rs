//! The rules a prover reads, as a lock file holds them: what each means, and whether the rules
//! now say as much as one locked.

use super::{Comparison, Meaning, Provers};
use crate::model::ModelDef;
use crate::verify::RuleId;
use std::collections::BTreeMap;
use std::fmt;

pub(in crate::verify) struct Reader {
    prover: usize,
    rule: &'static str,
    meaning: String,
}

impl Reader {
    pub(in crate::verify) fn meaning(&self) -> &str {
        &self.meaning
    }

    /// Whether the rule, called `name`, says as much as the meaning `locked` in the file
    /// called `short`: how it falls short, if it does.
    pub(in crate::verify) fn holds_to<'a>(
        &self,
        provers: &Provers,
        name: &'a str,
        short: &'a str,
        locked: &str,
    ) -> Result<(), Fallen<'a>> {
        match provers.provers[self.prover].compare(self.rule, locked) {
            Comparison::Kept => Ok(()),
            Comparison::Weaker { state } => Err(Fallen::Weaker { name, short, state }),
            Comparison::Unknown(reason) => Err(Fallen::Unknown { name, short, reason }),
        }
    }
}

/// How a rule a prover reads falls short of the meaning locked in a file: it says less (a state
/// passes it now that the locked rule refuses), or it is not known to say as much, and why.
pub(in crate::verify) enum Fallen<'a> {
    Weaker { name: &'a str, short: &'a str, state: String },
    Unknown { name: &'a str, short: &'a str, reason: String },
}

impl fmt::Display for Fallen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fallen::Weaker { name, short, state } => write!(
                f,
                "{name} says less than the rule locked in {short}: {state} passes it now, and the locked rule refuses it"
            ),
            Fallen::Unknown { name, short, reason } => write!(
                f,
                "{name} changed, and is not known to say as much as the rule locked in {short}: {reason}"
            ),
        }
    }
}

/// Each rule of `model` a prover reads, by the name a report gives it (the text the
/// file keys it by), and each one a prover cannot read, with why: that one
/// is kept as it is written only.
pub(in crate::verify) fn readings(
    provers: &Provers,
    model: &ModelDef,
) -> (Vec<(String, Reader)>, BTreeMap<String, String>) {
    let mut read = Vec::new();
    let mut unread = BTreeMap::new();
    for (index, prover) in provers.provers.iter().enumerate() {
        let aggregate = prover.aggregate();
        if model.aggregate_of(&aggregate).is_err() {
            continue;
        }
        for (rule, meaning) in prover.meanings() {
            let name = RuleId::new(aggregate.name.clone(), rule).to_string();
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
