//! The lock mode the environment picks, as a function of the values it reads.

use crate::verify::LockMode;

/// Each value a variable may have, and whether it turns the variable on.
const VALUES: [(Option<&str>, bool); 9] = [
    (None, false),
    (Some(""), false),
    (Some("0"), false),
    (Some("false"), false),
    (Some(" FALSE "), false),
    (Some("1"), true),
    (Some("true"), true),
    (Some(" 1 "), true),
    (Some("yes"), true),
];

#[test]
fn ci_wins_then_update_lock_then_check() {
    for (ci, ci_on) in VALUES {
        for (update, update_on) in VALUES {
            let wanted = match (ci_on, update_on) {
                (true, _) => LockMode::Ci,
                (false, true) => LockMode::Update,
                (false, false) => LockMode::Check,
            };
            assert_eq!(
                LockMode::from_values(ci, update),
                wanted,
                "CI={ci:?} UPDATE_VERIFY_LOCK={update:?}"
            );
        }
    }
}
