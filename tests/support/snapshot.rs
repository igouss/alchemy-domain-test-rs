//! Texts pinned in files. A test hands `assert_snapshot!` a name and a text; the text must be,
//! byte for byte, the file `tests/snapshots/<module path>/<name>.txt` of the crate under test
//! (the test binary's or library's name first), followed by one line break. Any difference fails
//! the test with a line diff.
//!
//! `UPDATE_SNAPSHOTS=1` writes each file from the text instead, and the test passes: review the
//! diff, and commit it. Where `CI` is set, `UPDATE_SNAPSHOTS` is refused: the test fails, so a
//! run there checks the files and never writes them.

use std::path::PathBuf;

/// Asserts that a text is its snapshot's: `assert_snapshot!("name", text)` compares `text` with
/// `tests/snapshots/<module path>/name.txt`, the module path the caller's.
macro_rules! assert_snapshot {
    ($name:literal, $text:expr) => {
        $crate::snapshot::compare(module_path!(), $name, &$text)
    };
}
pub(crate) use assert_snapshot;

/// Compares `text` with the snapshot `name` of the module `module`, or writes it when
/// `UPDATE_SNAPSHOTS=1` is set.
///
/// # Panics
///
/// When the file is not the text, when there is no file, when it cannot be read or written, and
/// when `UPDATE_SNAPSHOTS` is set to anything but `1`, or set where `CI` is.
#[track_caller]
pub(crate) fn compare(module: &str, name: &str, text: &str) {
    let path = snapshot_path(module, name);
    let shown = path.display();
    let kept = format!("{text}\n");
    if let Some(update) = std::env::var_os("UPDATE_SNAPSHOTS") {
        assert!(
            std::env::var_os("CI").is_none(),
            "UPDATE_SNAPSHOTS is refused where CI is set: {shown} is checked, not written"
        );
        assert!(
            update == "1",
            "UPDATE_SNAPSHOTS is {}: set it to 1 to write the snapshots, or unset it",
            update.display()
        );
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(error) = written.and_then(|()| std::fs::write(&path, &kept)) {
            panic!("could not write {shown}: {error}");
        }
        return;
    }
    let on_file = match std::fs::read_to_string(&path) {
        Ok(on_file) => on_file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            panic!("no snapshot at {shown}: UPDATE_SNAPSHOTS=1 writes it from this text:\n{text}")
        }
        Err(error) => panic!("could not read {shown}: {error}"),
    };
    assert!(
        on_file == kept,
        "the text is not the snapshot {shown} (- the file, + the text; lines quoted):\n{}\n\
         if the new text is right, UPDATE_SNAPSHOTS=1 writes it: commit the file",
        diff(&on_file, &kept)
    );
}

/// `tests/snapshots/`, under the root of the package the test belongs to, then the module path,
/// then `name.txt`. The root is the one `cargo test` names as it runs the test, so a binary built in
/// one checkout and run in another reads the other's files; run alone, the binary reads its own
/// checkout's.
fn snapshot_path(module: &str, name: &str) -> PathBuf {
    let root = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    let mut path = root.join("tests/snapshots");
    path.extend(module.split("::"));
    path.join(format!("{name}.txt"))
}

/// The lines of `was` and `now`, each marked `-` (only in `was`), `+` (only in `now`) or
/// left unmarked (in both), in the order of a longest common subsequence.
fn diff(was: &str, now: &str) -> String {
    let was: Vec<&str> = was.split('\n').collect();
    let now: Vec<&str> = now.split('\n').collect();
    let mut common = vec![vec![0_usize; now.len() + 1]; was.len() + 1];
    for i in (0..was.len()).rev() {
        for j in (0..now.len()).rev() {
            common[i][j] = if was[i] == now[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut lines) = (0, 0, Vec::new());
    while i < was.len() || j < now.len() {
        if i < was.len() && j < now.len() && was[i] == now[j] {
            lines.push(format!("  {:?}", was[i]));
            (i, j) = (i + 1, j + 1);
        } else if j == now.len() || (i < was.len() && common[i + 1][j] >= common[i][j + 1]) {
            lines.push(format!("- {:?}", was[i]));
            i += 1;
        } else {
            lines.push(format!("+ {:?}", now[j]));
            j += 1;
        }
    }
    lines.join("\n")
}
