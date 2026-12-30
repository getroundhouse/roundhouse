//! The hub's own tests cover when it reads a workspace's lines, and what it keeps of a refusal.

#![cfg(test)]

use std::time::SystemTime;

use client_core::RecordsFeed;
use protocol::model::{ChangeStatus, LineCounts, Observed};

use crate::support::{TestDaemon, known, wait_until};

/// The turn runs in a workspace no client has open.
#[test]
fn the_directory_shows_lines_changed_by_a_turn_without_following_the_workspace() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let feed = RecordsFeed::start(&daemon.client());
    let (workspace, chat) = daemon.workspace(&client);
    let before = now_ms();

    crate::support::prompt_and_wait(&client, &chat.id, "tool:echo changed > a.txt && echo new > new.txt");

    let changed = LineCounts { added: 2, removed: 1 };
    wait_until(
        "the copy to hold the lines",
        || matches!(feed.snapshot().workspace_lines(&workspace.id), Observed::AsOf { value, .. } if *value == changed),
    );
    let Observed::AsOf { as_of_ms, .. } = *feed.snapshot().workspace_lines(&workspace.id) else { unreachable!() };
    assert!((before..=now_ms()).contains(&as_of_ms), "read at {as_of_ms}, after {before}");
}

#[test]
fn only_the_client_following_the_workspace_sees_its_changed_files() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let both = RecordsFeed::start(&daemon.client());
    let _detail = both.follow_workspace(&workspace.id);
    let directory = RecordsFeed::start(&daemon.client());
    wait_until("the directory and detail", || {
        directory.snapshot().workspace(&workspace.id).is_some()
            && both.snapshot().workspace_detail(&workspace.id).is_some()
    });

    crate::support::prompt_and_wait(&client, &chat.id, "tool:echo changed > a.txt && echo new > new.txt");

    let summary = waiting::thread::wait_ok(|| {
        let snapshot = both.snapshot();
        match snapshot.workspace_changes(&workspace.id) {
            Some(Observed::Current { value }) if value.files.len() == 2 => Ok(value.clone()),
            _ => Err("waiting for both changed files"),
        }
    });
    let files: Vec<_> = summary.files.iter().map(|file| (file.path.as_str(), file.status, file.lines)).collect();
    let line = |added, removed| Some(LineCounts { added, removed });
    assert_eq!(
        files,
        [("a.txt", ChangeStatus::Modified, line(1, 1)), ("new.txt", ChangeStatus::Untracked, line(1, 0))]
    );
    assert_eq!(summary.lines, LineCounts { added: 2, removed: 1 });
    wait_until("the same line counts in the directory", || {
        known(directory.snapshot().workspace_lines(&workspace.id)) == Some(&summary.lines)
    });
    assert!(directory.snapshot().workspace_detail(&workspace.id).is_none());
    assert!(directory.snapshot().workspace_changes(&workspace.id).is_none());
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}
