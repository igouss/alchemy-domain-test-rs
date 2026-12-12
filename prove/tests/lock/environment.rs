//! Where the code sets no lock mode, the environment picks it; where it sets
//! one, the environment is not read. The test reruns each case in a child
//! process of this binary with `UPDATE_VERIFY_LOCK=1` and without `CI`.

use super::{lock_file, locked, passes, weaker};
use alchemy_domain_test::verify::LockMode;
use std::io;
use std::process::Command;

/// Locks the gauge, then verifies a weaker version of it against the lock in
/// `mode`: true when the weaker rule passes, as it does only when relocked.
fn weaker_passes(name: &str, mode: Option<LockMode>) -> bool {
    let file = lock_file(&format!("{name}-{}", std::process::id()));
    passes(locked::verify(&file, LockMode::Check).run());
    weaker::verify(&file, mode).run().is_ok()
}

#[test]
fn a_mode_set_in_code_is_kept_whatever_the_environment() {
    assert!(!weaker_passes("set-in-code", Some(LockMode::Check)));
}

#[test]
fn without_a_mode_the_environment_picks_it() {
    let on = |name| std::env::var(name).is_ok_and(|value| value == "1" || value == "true");
    let updating = on("UPDATE_VERIFY_LOCK") && !on("CI");
    assert_eq!(weaker_passes("from-the-environment", None), updating);
}

/// Runs one case of this file alone in a child process with
/// `UPDATE_VERIFY_LOCK=1` and without `CI`, and returns what it printed.
fn run_updating(case: &str) -> io::Result<String> {
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", &format!("environment::{case}")])
        .env("UPDATE_VERIFY_LOCK", "1")
        .env_remove("CI")
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn the_environment_picks_the_lock_mode_only_where_the_code_sets_none() {
    for case in [
        "a_mode_set_in_code_is_kept_whatever_the_environment",
        "without_a_mode_the_environment_picks_it",
    ] {
        let printed = run_updating(case).expect("the child test runs");
        assert!(printed.contains("test result: ok. 1 passed"), "{case}:\n{printed}");
    }
}
