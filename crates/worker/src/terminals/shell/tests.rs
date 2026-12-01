use std::sync::atomic::{AtomicBool, Ordering};

use portable_pty::{PtyPair, PtySize, PtySystem, native_pty_system};
use protocol::terminal::TerminalSize;

use super::command::shell;
use super::serving::{OPENING_A_PTY, open_pty};
use crate::testing::given;

/// The system's PTYs, noting whether a thread held [`OPENING_A_PTY`] as each opened.
#[derive(Default)]
struct Watched {
    alone: AtomicBool,
}

impl PtySystem for Watched {
    fn openpty(&self, size: PtySize) -> anyhow::Result<PtyPair> {
        self.alone.store(OPENING_A_PTY.is_locked(), Ordering::SeqCst);
        native_pty_system().openpty(size)
    }
}

/// Losing the race [`OPENING_A_PTY`] guards is too rare to show in a quick test, so this checks that an open holds the
/// lock. Nothing else in these tests opens a PTY, so only this one can hold it.
#[test]
fn a_pty_opens_only_while_no_other_is_opening() {
    let watched = Watched::default();

    open_pty(&watched, TerminalSize { cols: 80, rows: 24 }).unwrap();

    assert!(watched.alone.load(Ordering::SeqCst), "it opened without the lock");
}

#[test]
fn a_shell_given_what_a_test_gives_has_only_what_it_was_told() {
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some(), "Cargo sets it for a test");
    let gives = process::testing::git_environment();

    let command = shell(".", vec![("CARGO_PKG_NAME".into(), "told".into())], &given());

    let mut names: Vec<&str> = command.iter_full_env_as_str().map(|(name, _)| name).collect();
    names.sort_unstable();
    let gives = gives.vars().map(|(name, _)| name.to_str().unwrap());
    let mut expected: Vec<&str> = gives.chain(["CARGO_PKG_NAME", "COLORTERM", "TERM"]).collect();
    expected.sort_unstable();
    assert_eq!(names, expected);
}
