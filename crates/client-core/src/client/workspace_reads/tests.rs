use protocol::client::chat_lists::WorkspaceIndex;
use protocol::client::v7::ClientToHub;
use protocol::client::workspaces::{DetailChange, WorkspaceDetail, WorkspaceTerminals};
use protocol::model::{Rev, WorkspaceId};
use rrpc::{Delivery, Error, Opening, Result, Task};
use waiting::thread::wait;

use crate::client::list_watch_tests::Feed;
use crate::client::queries::{control_pipe, schedule};
use crate::{Connection, Hub};

type Stream = flume::Sender<Result<Delivery>>;

struct Server {
    revision: u64,
    streams: flume::Sender<(&'static str, Stream)>,
}

impl rrpc::Link for Server {
    fn enqueue(&self, _: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
        Err(Error::Unsupported)
    }

    fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
        Box::pin(async move {
            let rev = Rev::new(self.revision);
            let initial = match request.method.name {
                "Workspaces.list" if self.revision == 0 => return Err(Error::Internal),
                "Workspaces.list" => {
                    let mut row = protocol::fixtures::workspace_row("w");
                    row.rev = rev;
                    rrpc::encode(WorkspaceIndex { workspaces: vec![row.into()] })?
                }
                "Workspaces.detail" => {
                    let (id,): (WorkspaceId,) = rrpc::decode(&request.input)?;
                    if id.as_str() == "missing" {
                        return Err(Error::Expired);
                    }
                    let name = if id.as_str() == "wrong" { "w" } else { id.as_str() };
                    let mut detail = WorkspaceDetail::from(protocol::fixtures::workspace(name));
                    detail.rev = rev;
                    rrpc::encode(detail)?
                }
                "Workspaces.terminals" => {
                    let (id,): (WorkspaceId,) = rrpc::decode(&request.input)?;
                    rrpc::encode(WorkspaceTerminals { id, terminals: vec![] })?
                }
                _ => return Err(Error::Unsupported),
            };
            let (updates, stream) = flume::unbounded();
            self.streams.send((request.method.name, updates)).unwrap();
            Ok(Opening::Accepted { initial, through: 0, next: Some(Box::new(Feed(stream))) })
        })
    }
}

fn connect(revision: u64) -> (Connection, flume::Receiver<(&'static str, Stream)>) {
    let (client, _) = control_pipe("phone");
    let (streams, reads) = flume::unbounded();
    client.use_client_seven(ClientToHub::client(Server { revision, streams }), schedule).unwrap();
    (client, reads)
}

#[test]
fn a_failed_directory_is_distinct_from_an_empty_list_and_recovers_on_redial() {
    let (client, _reads) = connect(0);
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    wait("the initial failure", || feed.snapshot().directory_error() == Some(Error::Internal));
    assert!(!feed.snapshot().workspaces_loaded());
    let (next, reads) = connect(1);
    hub.carry_on_to(&next);
    wait("replacement list", || feed.snapshot().workspaces_loaded());
    let loaded = feed.snapshot();
    assert_eq!(loaded.directory_error(), None);

    let (name, list) = reads.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(name, "Workspaces.list");
    list.send(Err(Error::Timeout)).unwrap();
    wait("a failed refresh", || feed.snapshot().directory_error() == Some(Error::Timeout));
    let stale = feed.snapshot();
    assert!(stale.changes_since(&loaded).any());
    assert!(stale.workspaces_loaded());
    assert_eq!(stale.workspaces(), loaded.workspaces());
    let pane = feed.follow_workspace(&"w".into());
    wait("the detail to arrive independently", || feed.snapshot().workspace_detail(pane.workspace()).is_some());
    assert_eq!(feed.snapshot().workspace_detail_error(pane.workspace()), None);
    assert_eq!(feed.snapshot().directory_error(), Some(Error::Timeout));
}

#[test]
fn two_panes_share_one_read_across_restore_until_the_last_leaves() {
    let (client, reads) = connect(99);
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let id = WorkspaceId::from("w");
    let revision = || feed.snapshot().workspace_detail(&id).map(|w| w.rev.get());
    let first = feed.follow_workspace(&id);
    let second = feed.follow_workspace(&id);
    wait("the original detail and directory", || revision() == Some(99) && feed.snapshot().workspaces_loaded());
    assert_eq!(reads.len(), 2);
    drop(first);
    let (next, resumed) = connect(1);
    hub.carry_on_to(&next);
    wait("the restored directory and detail", || {
        revision() == Some(1) && feed.snapshot().workspace(&id).is_some_and(|row| row.rev.get() == 1)
    });
    let streams: std::collections::HashMap<_, _> = resumed.try_iter().collect();
    let detail = &streams["Workspaces.detail"];
    let saved =
        DetailChange::Saved { path: None, base_ref: None, port_base: 55000, comment_draft: None, rev: Rev::new(2) };
    detail.send(Ok(Delivery::Value(rrpc::encode(saved).unwrap(), 1))).unwrap();
    wait("the next saved value", || revision() == Some(2));
    drop(second);
    wait("the pane to let go", || detail.is_disconnected() && revision().is_none());
    assert!(feed.snapshot().workspace(&id).is_some());

    let missing = feed.follow_workspace(&"missing".into());
    wait("an expired read", || feed.snapshot().workspace_missing(missing.workspace()));
    drop(missing);
    wait("the denial to leave with its pane", || !feed.snapshot().workspace_missing(&"missing".into()));
    streams["Workspaces.list"].send(Err(Error::Unauthorized)).unwrap();
    wait("revocation", || !feed.snapshot().workspaces_loaded());
}

#[test]
fn a_failed_pane_reports_the_error_until_reopened_and_expiry_removes_its_published_detail() {
    let (connection, reads) = connect(3);
    let hub = Hub::caught_up_on(&connection);
    let feed = hub.records().unwrap();
    let id = WorkspaceId::from("w");
    let pane = feed.follow_workspace(&id);
    wait("both baselines", || feed.snapshot().workspaces_loaded() && feed.snapshot().workspace_detail(&id).is_some());
    let streams: std::collections::HashMap<_, _> = reads.try_iter().collect();
    let detail = &streams["Workspaces.detail"];
    detail.send(Err(Error::Internal)).unwrap();
    wait("the detail failure", || feed.snapshot().workspace_detail_error(&id) == Some(Error::Internal));
    assert!(feed.snapshot().workspace_detail(&id).is_some());
    assert!(!feed.snapshot().workspace_missing(&id));
    assert!(feed.snapshot().directory_error().is_none());
    drop(pane);
    wait("the failed read to be released", || {
        feed.snapshot().workspace_detail(&id).is_none() && feed.snapshot().workspace_detail_error(&id).is_none()
    });
    assert!(detail.is_disconnected());
    let _reopened = feed.follow_workspace(&id);
    let (name, replacement) = reads.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(name, "Workspaces.detail");
    wait("reopened detail", || feed.snapshot().workspace_detail(&id).is_some());
    replacement.send(Err(Error::Expired)).unwrap();
    wait("deletion after publication", || feed.snapshot().workspace_missing(&id));
    assert!(feed.snapshot().workspace_detail(&id).is_none());
    assert!(feed.snapshot().workspace_detail_error(&id).is_none());
    assert!(reads.is_empty());
}

#[test]
fn a_hidden_terminal_list_and_an_unrelated_detail_can_fail_independently() {
    let (connection, reads) = connect(1);
    let hub = Hub::caught_up_on(&connection);
    let feed = hub.records().unwrap();
    let shown = WorkspaceId::from("w");
    let hidden = WorkspaceId::from("hidden");
    let _visible = feed.follow_workspace(&shown);
    let shells = feed.follow_terminals(&hidden);
    wait("the visible pane and retained shells", || {
        let now = feed.snapshot();
        now.workspaces_loaded() && now.workspace_detail(&shown).is_some() && now.terminals_loaded(&hidden)
    });
    let streams: std::collections::HashMap<_, _> = reads.try_iter().collect();
    let before = feed.snapshot();

    streams["Workspaces.terminals"].send(Err(Error::Internal)).unwrap();
    wait("the hidden failure", || feed.snapshot().terminals_error(&hidden) == Some(Error::Internal));
    let failed = feed.snapshot();
    let changes = failed.changes_since(&before);
    assert!(changes.any() && changes.terminals(&hidden));
    assert!(!changes.workspaces() && !changes.workspace(&shown) && !changes.terminals(&shown));
    assert!(!changes.workspace(&hidden));
    assert!(failed.terminals_loaded(&hidden));
    assert_eq!(failed.directory_error(), None);
    assert_eq!(failed.workspace_detail_error(&hidden), None);
    assert_eq!(failed.terminals_error(&shown), None);

    let other = feed.follow_workspace(&hidden);
    let (name, detail) = reads.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(name, "Workspaces.detail");
    wait("the other detail", || feed.snapshot().workspace_detail(&hidden).is_some());
    let loaded = feed.snapshot();
    detail.send(Err(Error::Timeout)).unwrap();
    wait("the detail failure", || feed.snapshot().workspace_detail_error(&hidden) == Some(Error::Timeout));
    let both = feed.snapshot();
    let changes = both.changes_since(&loaded);
    assert!(changes.any() && changes.workspace(&hidden));
    assert!(!changes.workspaces() && !changes.workspace(&shown) && !changes.terminals(&hidden));
    assert_eq!(both.terminals_error(&hidden), Some(Error::Internal));
    assert_eq!(both.directory_error(), None);
    assert_eq!(both.workspace_detail_error(&shown), None);

    drop(shells);
    wait("the failed terminal read to leave", || feed.snapshot().terminals_error(&hidden).is_none());
    assert_eq!(feed.snapshot().workspace_detail_error(&hidden), Some(Error::Timeout));
    let (next, _resumed) = connect(2);
    hub.carry_on_to(&next);
    wait("a replacement detail", || feed.snapshot().workspace_detail(&hidden).is_some_and(|d| d.rev.get() == 2));
    assert_eq!(feed.snapshot().workspace_detail_error(&hidden), None);
    drop(other);
}

#[test]
fn a_mismatched_detail_does_not_block_publication_of_other_reads() {
    let (connection, _reads) = connect(1);
    let hub = Hub::caught_up_on(&connection);
    let feed = hub.records().unwrap();
    let wrong = feed.follow_workspace(&"wrong".into());
    wait("the mismatched detail", || {
        feed.snapshot().workspace_detail_error(wrong.workspace()) == Some(Error::Malformed)
    });
    let shown = WorkspaceId::from("w");
    assert!(feed.snapshot().workspace_detail(&shown).is_none());

    let _terminals = feed.follow_terminals(&shown);
    let _detail = feed.follow_workspace(&shown);
    wait("the visible pane", || {
        let now = feed.snapshot();
        now.workspaces_loaded() && now.workspace_detail(&shown).is_some() && now.terminals_loaded(&shown)
    });
    let now = feed.snapshot();
    assert_eq!(now.workspace_detail_error(wrong.workspace()), Some(Error::Malformed));
    assert_eq!(now.workspace_detail_error(&shown), None);
    assert_eq!(now.directory_error(), None);
    drop(wrong);
    wait("the failed read to leave", || feed.snapshot().workspace_detail_error(&"wrong".into()).is_none());
}
