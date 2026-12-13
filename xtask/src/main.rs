//! The repository's gates as one command, `cargo xtask gates [fast|full]`; the pre-commit check
//! that the tree a commit records passed the full tier; and the public API snapshots of the
//! published crates. xtask/README.md says what each check guarantees.

mod api;
mod cases;
mod comments;
mod copies;
mod derived;
mod docs;
mod examples;
mod expected;
mod gates;
mod not_ported;
mod outcome;
mod process;
mod reach;
mod refusals;
mod rules;
mod tables;
mod traced;
mod tree;
mod typed_errors;
mod upstream;
mod wasm;

use std::error::Error;
use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What a step that cannot go on returns: the gate fails closed on it.
type Fallible<T> = Result<T, Box<dyn Error>>;

/// Which checks a gate run makes: `fast` the Rust ones, `full` those, the tests on the MSRV
/// toolchain and the wasm ones.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tier {
    Fast,
    Full,
}

impl Tier {
    fn name(self) -> &'static str {
        match self {
            Tier::Fast => "fast",
            Tier::Full => "full",
        }
    }
}

/// The name the pre-commit hook is registered under, beside the owner's `token-budget`.
const HOOK: &str = "xtask-gates";

const USAGE: &str = "usage: cargo xtask gates [fast|full] | pre-commit | install-hook | public-api [--update] | refusals | derive-paths | typed-errors | home-paths | copies | comments | test-msrv";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let passed = match args.as_slice() {
        ["gates"] | ["gates", "fast"] => gates::run(Tier::Fast),
        ["gates", "full"] => gates::run(Tier::Full),
        ["pre-commit"] => tree::pre_commit(),
        ["install-hook"] => install_hook(),
        ["public-api"] => gates::alone("public-api", api::check()),
        ["public-api", "--update"] => api::update(),
        ["refusals"] => gates::alone("refusals", gates::refused()),
        ["derive-paths"] => gates::alone("derive-paths", gates::derive_paths()),
        ["typed-errors"] => gates::alone("typed-errors", gates::typed_errors()),
        ["home-paths"] => gates::alone("home-paths", gates::home_paths()),
        ["copies"] => gates::alone("copies", gates::copied()),
        ["comments"] => {
            gates::alone("comments", rules::files().and_then(|files| comments::check(&files)))
        }
        ["test-msrv"] => gates::checked(gates::on_msrv),
        _ => Err(USAGE.into()),
    };
    match passed {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Writes one line of the result to standard output: the lines are what the gate reports, so a
/// line that cannot be written fails it, where `println!` would panic.
fn say(line: impl Display) -> Fallible<()> {
    writeln!(io::stdout().lock(), "{line}")?;
    Ok(())
}

/// The workspace's root: the directory above this crate's, as `cargo run` names it when it runs
/// the xtask. Read as the xtask runs, not as it is built: a binary built in one checkout and
/// reused by another (a copied target directory) checks the checkout it is run in.
fn root() -> Fallible<PathBuf> {
    let manifest_dir =
        std::env::var_os("CARGO_MANIFEST_DIR").ok_or("run the xtask with cargo xtask")?;
    let root = Path::new(&manifest_dir).parent().ok_or("xtask has no parent directory")?;
    Ok(root.to_path_buf())
}

/// The workspace's target directory: `CARGO_TARGET_DIR`, or `target` at its root.
fn target_dir() -> Fallible<PathBuf> {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(root()?.join("target")),
    }
}

/// Where the gates keep their logs, stamps and temporary index: under the target directory.
fn state_dir() -> Fallible<PathBuf> {
    let dir = target_dir()?.join("xtask");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Prints the `git config` lines that register `cargo xtask pre-commit` as a pre-commit hook of
/// this clone, and the lines that remove it. It runs none of them: git configuration is the
/// maintainer's to change.
fn install_hook() -> Fallible<bool> {
    say("# Register the gate's pre-commit check (beside token-budget):")?;
    say(format!("git config --local hook.{HOOK}.event pre-commit"))?;
    say(format!("git config --local hook.{HOOK}.command 'cargo xtask pre-commit'"))?;
    say("# Remove it:")?;
    say(format!("git config --local --unset hook.{HOOK}.event"))?;
    say(format!("git config --local --unset hook.{HOOK}.command"))?;
    Ok(true)
}
