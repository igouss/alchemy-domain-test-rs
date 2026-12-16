//! The commands the gates run: one at a time, from the workspace's root, each one's output in a
//! log of its own, with nothing in the environment that could relax a lint.

use crate::outcome::Outcome;
use crate::{Fallible, root, state_dir};
use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// How a command ended, and where its output is.
pub(crate) struct Ran {
    /// Its exit code: `None` when a signal ended it.
    pub(crate) code: Option<i32>,
    /// Its standard output and standard error, interleaved.
    pub(crate) log: PathBuf,
}

impl Ran {
    pub(crate) fn succeeded(&self) -> bool {
        self.code == Some(0)
    }

    pub(crate) fn output(&self) -> Fallible<String> {
        Ok(std::fs::read_to_string(&self.log)?)
    }

    /// `exit 0`, `exit 101`, or `killed`.
    pub(crate) fn exit(&self) -> String {
        match self.code {
            Some(code) => format!("exit {code}"),
            None => "killed".to_string(),
        }
    }

    /// What the check that ran it decided, its log the evidence the gate keeps if it failed.
    pub(crate) fn outcome(&self, passed: bool, detail: impl Into<String>) -> Outcome {
        let mut outcome = Outcome::of(passed, detail);
        outcome.evidence.push(self.log.clone());
        outcome
    }
}

/// A command run from the workspace's root, without the variables that add compiler or rustdoc
/// flags, point clippy at another configuration, or let the tests rewrite their snapshots or lock
/// files, and with cargo's build jobs at four.
pub(crate) fn command(program: impl AsRef<OsStr>) -> Fallible<Command> {
    let mut command = Command::new(program);
    command
        .current_dir(root()?)
        .env("CARGO_BUILD_JOBS", "4")
        .env("CARGO_TERM_COLOR", "never")
        .env("NO_COLOR", "1")
        .env_remove("CLIPPY_CONF_DIR")
        .env_remove("UPDATE_SNAPSHOTS")
        .env_remove("UPDATE_VERIFY_LOCK");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().ends_with("RUSTFLAGS") || key == "RUSTDOCFLAGS" {
            command.env_remove(key);
        }
    }
    Ok(command)
}

/// Cargo with `args`: the cargo that runs this xtask.
pub(crate) fn cargo<'a>(args: impl IntoIterator<Item = &'a str>) -> Fallible<Command> {
    let mut cargo = command(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))?;
    cargo.args(args);
    Ok(cargo)
}

pub(crate) fn logs() -> Fallible<PathBuf> {
    let logs = state_dir()?.join("logs");
    std::fs::create_dir_all(&logs)?;
    Ok(logs)
}

/// Runs `command` to its end, its output in `target/xtask/logs/<name>.log`, where the next run of
/// the same name writes its own.
pub(crate) fn logged(name: &str, mut command: Command) -> Fallible<Ran> {
    let log = logs()?.join(format!("{name}.log"));
    let out = File::create(&log)?;
    let err = out.try_clone()?;
    let status = command.stdin(Stdio::null()).stdout(out).stderr(err).status()?;
    Ok(Ran { code: status.code(), log })
}

/// Runs `command` to its end and returns its standard output; any other exit than 0 is an error
/// that carries its standard error.
pub(crate) fn read(mut command: Command) -> Fallible<String> {
    let output = command.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        let shown = format!("{command:?}");
        return Err(
            format!("{shown} failed: {}", String::from_utf8_lossy(&output.stderr).trim()).into()
        );
    }
    Ok(String::from_utf8(output.stdout)?)
}
