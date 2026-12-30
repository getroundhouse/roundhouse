//! The hub's tests cover when it tells a worker to watch. The worker's tests cover which writes wake a summary.

#![cfg(test)]

use std::path::{Path, PathBuf};

use client_core::Connection;
use protocol::client::workspaces::{DetailChange, WorkspaceDetail, WorkspacesClient};
use protocol::model::{ChangeSummary, ChangedFile, LineCounts, Observed};

use crate::support::TestDaemon;

struct Changes<'a> {
    daemon: &'a TestDaemon,
    _client: Connection,
    updates: rrpc::Updates<WorkspaceDetail, DetailChange>,
}

impl Changes<'_> {
    fn next_current(&mut self, wanted: impl Fn(&ChangeSummary) -> bool) -> ChangeSummary {
        self.daemon.runtime().block_on(waiting::task::for_signal("a current change summary", async {
            loop {
                let changes = match self.updates.next().await.unwrap() {
                    rrpc::Update::Replace(detail) => detail.changes,
                    rrpc::Update::Value(DetailChange::Changes(changes)) => changes,
                    _ => continue,
                };
                if let Observed::Current { value } = changes
                    && wanted(&value)
                {
                    return value;
                }
            }
        }))
    }
}

fn followed(daemon: &TestDaemon) -> (PathBuf, Changes<'_>, ChangeSummary) {
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let worktree = PathBuf::from(made.path.unwrap());
    std::fs::write(worktree.join(".gitignore"), "target/\n").unwrap();
    crate::support::prompt_and_wait(&client, &chat.id, "tool:true");

    let copy = daemon.client();
    let api: WorkspacesClient = copy.application_client().unwrap();
    let watching = daemon.runtime().block_on(api.detail(made.id).watch()).unwrap();
    let (initial, updates) = watching.into_parts();
    let mut changes = Changes { daemon, _client: copy, updates };
    let first = match initial.changes {
        Observed::Current { value } if file(&value, ".gitignore").is_some() => value,
        _ => changes.next_current(|summary| file(summary, ".gitignore").is_some()),
    };
    (worktree, changes, first)
}

fn file<'a>(summary: &'a ChangeSummary, path: &str) -> Option<&'a ChangedFile> {
    summary.files.iter().find(|file| file.path == path)
}

fn write(worktree: &Path, path: &str, text: &str) {
    let file = worktree.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

#[test]
fn an_edit_outside_any_turn_reaches_a_client_that_follows_the_workspace() {
    let daemon = TestDaemon::start();
    let (worktree, mut connection, first) = followed(&daemon);

    write(&worktree, "edited.txt", "one\ntwo\nthree\n");
    let made = connection.next_current(|summary| file(summary, "edited.txt").is_some());
    write(&worktree, "edited.txt", "one\ntwo\nthree\nfour\n");
    let edited = connection.next_current(|summary| {
        file(summary, "edited.txt").is_some_and(|edited| edited.lines == Some(LineCounts { added: 4, removed: 0 }))
    });

    assert!(file(&first, "edited.txt").is_none());
    let (made, edited) = (file(&made, "edited.txt").unwrap(), file(&edited, "edited.txt").unwrap());
    assert!(made.version.is_some() && edited.version.is_some(), "{made:?}, {edited:?}");
    assert_ne!(made.version, edited.version, "the edit gave it another version");
}

/// That the build wakes no summary at all is the worker's own test, `an_ignored_folder_wakes_no_summary`.
#[test]
fn a_build_into_an_ignored_folder_brings_no_summary() {
    let daemon = TestDaemon::start();
    let (worktree, mut connection, _) = followed(&daemon);

    for n in 0..1_000 {
        write(&worktree, &format!("target/debug/deps/{}/{n}.o", n % 10), "built\n");
    }
    // The next summary must already include the edit. A summary from the build alone would arrive first.
    write(&worktree, "edited.txt", "one\n");
    let edited = connection.next_current(|_| true);
    assert!(file(&edited, "edited.txt").is_some(), "{edited:?}");
    assert!(edited.files.iter().all(|file| !file.path.starts_with("target/")), "{edited:?}");
}
