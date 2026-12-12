//! The tree a gate run checks, named as git names it, and the stamp a full pass leaves for it:
//! what the pre-commit check reads.

use crate::process::{command, read};
use crate::{Fallible, say, state_dir};
use std::path::PathBuf;

/// The working tree as a commit of everything in it would record it (`git add -A`): its tree's
/// id, written through an index of the gate's own, so the real index and every ref stay as they
/// are; and `git status`, which also tells a file the ignore rules hide from one they do not.
#[derive(PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) tree: String,
    status: String,
}

impl Snapshot {
    pub(crate) fn take() -> Fallible<Snapshot> {
        let index = state_dir()?.join("index");
        if index.exists() {
            std::fs::remove_file(&index)?;
        }
        let mut add = git(["add", "--all"])?;
        add.env("GIT_INDEX_FILE", &index);
        read(add)?;
        let mut write = git(["write-tree"])?;
        write.env("GIT_INDEX_FILE", &index);
        let tree = read(write)?.trim().to_string();
        let status = read(git(["status", "--porcelain=v1", "--untracked-files=all"])?)?;
        Ok(Snapshot { tree, status })
    }
}

pub(crate) fn git<'a>(args: impl IntoIterator<Item = &'a str>) -> Fallible<std::process::Command> {
    let mut git = command("git")?;
    git.args(args);
    Ok(git)
}

fn stamp(tree: &str) -> Fallible<PathBuf> {
    Ok(state_dir()?.join("passed").join(tree))
}

/// Records that the full tier passed on `tree`.
pub(crate) fn mark_passed(tree: &str) -> Fallible<()> {
    let stamp = stamp(tree)?;
    if let Some(dir) = stamp.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(stamp, "GATES: PASS (full)\n")?;
    Ok(())
}

/// The pre-commit check: the tree the commit records (`git write-tree` of the index the commit
/// is made from) passed the full tier, as its stamp says. It runs nothing heavy.
pub(crate) fn pre_commit() -> Fallible<bool> {
    let tree = read(git(["write-tree"])?)?.trim().to_string();
    if stamp(&tree)?.exists() {
        say(format!("xtask pre-commit: the tree {tree} passed cargo xtask gates full"))?;
        return Ok(true);
    }
    say(format!("xtask pre-commit: the tree {tree} has no full pass: run cargo xtask gates full"))?;
    say("(and commit exactly the tree it checked: every change, staged)")?;
    Ok(false)
}
