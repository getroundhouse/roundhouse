use std::ffi::OsStr;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use portable_pty::{PtyPair, PtySize, PtySystem, native_pty_system};
use protocol::terminal::TerminalSize;
use terminal_state::Mirror;
use tokio::sync::mpsc;

use super::Frame;
use super::command::environment;
use super::serving::{OPENING_A_PTY, open_pty};
use super::watching::Watching;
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
/// lock. Another test's shell can hold it as it starts, which would hide a missing lock on that run only.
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

    let mut command = Command::new("sh");

    environment(&mut command, &[("CARGO_PKG_NAME".into(), "told".into())], &given());

    let gives = gives.vars().map(|(name, _)| name.to_str().unwrap());
    let mut expected: Vec<&str> = gives.chain(["CARGO_PKG_NAME", "COLORTERM", "TERM"]).collect();
    expected.sort_unstable();
    assert_eq!(names(&command), expected);
}

/// What `command`'s program has: this process's, but what it takes out, and what it sets.
fn names(command: &Command) -> Vec<String> {
    let told: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
    let changed = |name: &OsStr| told.iter().any(|(changed, _)| *changed == name);
    let inherited = std::env::vars_os().map(|(name, _)| name).filter(|name| !changed(name));
    let set = told.iter().filter(|(_, value)| value.is_some()).map(|(name, _)| name.to_os_string());
    let mut names: Vec<String> = inherited.chain(set).map(|name| name.into_string().unwrap()).collect();
    names.sort_unstable();
    names
}

#[tokio::test(start_paused = true)]
async fn a_terminal_nobody_reads_makes_no_picture() {
    let mut mirror = Mirror::answering(TerminalSize { cols: 80, rows: 24 }, |_| {}).unwrap();
    let mut watching = Watching::new("t".into());

    mirror.write(b"before");
    watching.changed(&mirror);
    assert!(watching.due().is_none(), "it had no reader yet");

    let (frames, mut read) = mpsc::channel(1);
    watching.watch(frames);
    assert!(watching.due().is_some());
    let permit = watching.room().unwrap().acquire_owned().await.unwrap();
    watching.send(&mut mirror, permit);
    assert!(matches!(read.try_recv(), Ok(Frame::Picture(..))));

    drop(read);
    mirror.write(b"after");
    watching.changed(&mirror);
    tokio::time::advance(Duration::from_secs(5)).await;
    assert!(watching.due().is_none(), "its reader has gone");
}
