//! The hub's own tests cover when it reads a workspace's lines, and what it keeps of a refusal.

#![cfg(test)]

use std::time::SystemTime;

use client_core::RecordsFeed;
use protocol::client::subscriptions::Subject;
use protocol::client::titles::RenameOutcome;
use protocol::client::{HubFrame, HubNotice};
use protocol::model::{ChangeStatus, ChangeSummary, LineCounts, Observation, Observed};

use crate::support::{TestDaemon, changes_in, following, wait_for_turn_end, wait_until};

/// The turn runs in a workspace no client has open.
#[test]
fn a_turn_that_changes_files_has_a_client_that_follows_the_hub_hold_its_workspace_s_lines() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let feed = RecordsFeed::start(&daemon.client());
    let (workspace, session) = daemon.workspace(&client);
    let before = now_ms();

    client.session_prompt(&session.id, "tool:echo changed > a.txt && echo new > new.txt", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    let changed = LineCounts { added: 2, removed: 1 };
    wait_until(
        "the copy to hold the lines",
        || matches!(feed.snapshot().workspace_lines(&workspace.id), Observed::AsOf { value, .. } if *value == changed),
    );
    let Observed::AsOf { as_of_ms, .. } = *feed.snapshot().workspace_lines(&workspace.id) else { unreachable!() };
    assert!((before..=now_ms()).contains(&as_of_ms), "read at {as_of_ms}, after {before}");
}

/// Current without asking, since the worker watches the worktree once the turn has started it. A client that follows
/// only the hub is sent the lines and none of the files.
#[test]
fn a_turn_that_changes_files_has_a_client_that_follows_the_workspace_hold_its_files() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let mut both = following(&daemon, vec![Subject::Hub, Subject::Workspace { id: workspace.id.clone() }]);
    let mut hub_only = following(&daemon, vec![Subject::Hub]);

    client.session_prompt(&session.id, "tool:echo changed > a.txt && echo new > new.txt", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    // The files of the turn, after the empty summary the watch sent first.
    let of_the_turn =
        |changes: &&Observed<ChangeSummary>| matches!(changes, Observed::Current { value } if value.files.len() == 2);
    both.until("the files", |sent| sent.iter().filter_map(changes_in).any(|changes| of_the_turn(&changes)));
    let changes = both.sent.iter().filter_map(changes_in).find(of_the_turn).unwrap();
    let Observed::Current { value: summary } = changes else { unreachable!() };
    let files: Vec<_> = summary.files.iter().map(|file| (file.path.as_str(), file.status, file.lines)).collect();
    let line = |added, removed| Some(LineCounts { added, removed });
    assert_eq!(
        files,
        [("a.txt", ChangeStatus::Modified, line(1, 1)), ("new.txt", ChangeStatus::Untracked, line(1, 0))]
    );
    assert_eq!(summary.lines, LineCounts { added: 2, removed: 1 });
    // At the hub's level, after the files, so once the client that follows only the hub has it, it has every notice of
    // the read.
    let renaming = client.send(test_hub::rename_workspace(&workspace.id, "Renamed"));
    assert_eq!(renaming.wait(), Ok(RenameOutcome::Renamed));
    hub_only.until("the rename", |sent| sent.iter().any(renamed));
    assert_eq!(hub_only.sent.iter().rev().find_map(lines_in), Some(summary.lines), "the lines");
    assert!(!hub_only.sent.iter().any(|frame| changes_in(frame).is_some()), "{:#?}", hub_only.sent);
}

fn lines_in(frame: &HubFrame) -> Option<LineCounts> {
    let HubFrame::Notice { notice: HubNotice::Observation(Observation::WorkspaceLines { lines, .. }), .. } = frame
    else {
        return None;
    };
    let (Observed::Current { value } | Observed::AsOf { value, .. }) = lines else { return None };
    Some(*value)
}

fn renamed(frame: &HubFrame) -> bool {
    let HubFrame::Notice { notice: HubNotice::Workspace(workspace), .. } = frame else { return false };
    workspace.title.as_ref().map(protocol::model::Title::as_str) == Some("Renamed")
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}
