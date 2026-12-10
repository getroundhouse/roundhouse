//! Verifies the full-duplex in-memory [`WorkerLink`] and [`crate::server::serve_stream`] pipeline end to end.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::subscriptions::{Follow, Subscribe, Subscription};
use protocol::client::workspaces::WorkspaceStatus;
use protocol::client::{ClientRequest, ClientResponse, Hello, HubFrame, HubNotice, ReplyOutcome};
use protocol::frame;
use protocol::model::{
    Branch, BranchName, Branches, CommitId, GitStatus, Head, InstanceId, Observation, Observed, RepoId, Rev, SessionId,
    Terminal, TerminalId, WorkspaceId,
};
use protocol::terminal::{
    Numbering, PictureSending, RowJson, RowNumber, ScreenState, Shown, Span, TerminalPicture, TerminalRow, TerminalSize,
};
use protocol::worker::{AskId, AskOutcome, AskReply, WorkerAsk, WorkerFrame, WorkerRequest, WorkerResponse};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf};
use tokio::time::timeout;

use super::{IncomingFromHub, STOP_GRACE, WorkerEnd};
use crate::clock::Clock;
use crate::hub::{Hub, InMemoryHub};
use crate::server::serve_stream;
use crate::store::WorkspacePlacement;
use crate::store::tests::{idle_session, workspace_w};
use crate::versions;

const WAIT: Duration = Duration::from_secs(5);

struct ClientEnd {
    lines: Lines<BufReader<ReadHalf<DuplexStream>>>,
    write: WriteHalf<DuplexStream>,
    seen: Vec<HubFrame>,
}

impl ClientEnd {
    async fn greeted(hub: &Arc<Hub>) -> Self {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (read, write) = tokio::io::split(server);
        tokio::spawn(serve_stream(Arc::clone(hub), read, write));
        let (read, write) = tokio::io::split(client);
        let mut end = Self { lines: BufReader::new(read).lines(), write, seen: Vec::new() };
        let hello = ClientRequest::Hello(Hello {
            protocol_version: versions::CLIENTS.newest,
            client: "in-memory-test".into(),
            oldest_protocol_version: None,
            device: None,
        });
        assert!(matches!(end.call(1, &hello).await, ReplyOutcome::Response(ClientResponse::Hello(_))));
        end
    }

    async fn write(&mut self, id: u64, request: &ClientRequest) {
        let body = serde_json::to_string(request).unwrap();
        let line = format!(r#"{{"id":{id},"request":{body}}}"#);
        self.write.write_all(format!("{line}\n").as_bytes()).await.unwrap();
    }

    async fn reply_to(&mut self, id: u64) -> ReplyOutcome {
        loop {
            let frame = self.next_frame().await;
            if let HubFrame::Reply { id: reply_id, outcome } = frame {
                if reply_id == id {
                    return outcome;
                }
                self.seen.push(HubFrame::Reply { id: reply_id, outcome });
            } else {
                self.seen.push(frame);
            }
        }
    }

    async fn call(&mut self, id: u64, request: &ClientRequest) -> ReplyOutcome {
        self.write(id, request).await;
        self.reply_to(id).await
    }

    async fn next_frame(&mut self) -> HubFrame {
        let line = timeout(WAIT, self.lines.next_line()).await.unwrap().unwrap().expect("hub closed stream");
        frame::decode(line.as_bytes()).unwrap()
    }

    async fn wait_for(&mut self, predicate: impl Fn(&HubFrame) -> bool) {
        if self.seen.iter().any(&predicate) {
            return;
        }
        loop {
            let frame = self.next_frame().await;
            let matched = predicate(&frame);
            self.seen.push(frame);
            if matched {
                return;
            }
        }
    }
}

fn hub_with_workspace(opener: Option<crate::hub::WorkerOpener>) -> Arc<Hub> {
    let hub = Hub::in_memory(InMemoryHub {
        clock: Clock::fixed(1_700_000_000_000),
        worker_opener: opener,
        ..InMemoryHub::default()
    })
    .unwrap();
    hub.store().add_repo(&RepoId::from("r"), "repo", "/repo", 1_700_000_000_000).unwrap();
    let mut workspace = workspace_w(1_700_000_000_000);
    workspace.path = Some("/repo/w".into());
    hub.store().insert_workspace(&workspace, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    hub.store().insert_session(&idle_session(1_700_000_000_000), None).unwrap();
    hub
}

fn sample_picture() -> TerminalPicture {
    let row = RowJson::new(&TerminalRow {
        spans: vec![Span { text: "$ ".into(), ..Span::default() }],
        ..TerminalRow::default()
    })
    .unwrap();
    let shown = Shown {
        numbering: Numbering::new(1),
        size: TerminalSize { cols: 80, rows: 1 },
        top: RowNumber::new(0),
        first: RowNumber::new(0),
        rows: vec![row],
        cursor: None,
        state: ScreenState::default(),
    };
    PictureSending::default().next(shown, |_| None).unwrap()
}

async fn next_ask_answer(worker: &mut WorkerEnd) -> protocol::worker::AskAnswer {
    timeout(WAIT, async {
        loop {
            match worker.next_from_hub().await.expect("worker stream stayed open") {
                IncomingFromHub::AskAnswer(ans) => break *ans,
                IncomingFromHub::Call { .. } => {}
            }
        }
    })
    .await
    .expect("AskAnswer from hub")
}

#[tokio::test]
async fn in_memory_worker_streams_branches_terminal_pictures_and_asks_end_to_end() {
    let hub = hub_with_workspace(None);
    let ws = WorkspaceId::from("w");
    let (link, mut worker) = hub.attach_in_memory_worker(ws.clone(), InstanceId::from("w")).await.unwrap();
    let term_id = TerminalId::from("t-1");
    let terminal = Terminal {
        id: term_id.clone(),
        workspace_id: ws.clone(),
        opened_at_ms: 1_700_000_000_000,
        rev: Rev::default(),
    };
    hub.seed_terminal(terminal, &link, false).await.unwrap();

    let mut client = ClientEnd::greeted(&hub).await;
    let sub = ClientRequest::Subscribe(Subscribe {
        stop: Vec::new(),
        start: vec![
            Subscription::new(1, Follow::Hub),
            Subscription::new(2, Follow::Terminal { id: term_id.clone() }),
            Subscription::new(3, Follow::Workspace { id: ws.clone() }),
        ],
    });
    client.write(2, &sub).await;
    let (call_id, request) = timeout(WAIT, worker.next_call()).await.unwrap().expect("TerminalWatch call");
    assert!(matches!(request, WorkerRequest::TerminalWatch(ref watch) if watch.terminal == term_id));
    assert!(worker.reply(call_id, Ok(WorkerResponse::Ok)));
    assert!(matches!(client.reply_to(2).await, ReplyOutcome::Response(ClientResponse::Subscribed(_))));
    assert!(worker.send(WorkerFrame::TerminalPicture { terminal: term_id.clone(), picture: sample_picture() }));
    client.wait_for(|f| matches!(f, HubFrame::TerminalPicture { subscription_id: 2, .. })).await;

    let branches = Branches {
        head: Head::Branch { name: BranchName::from("main") },
        had: vec![Branch { name: BranchName::from("main"), tip: CommitId::from("abc"), upstream: None }],
    };
    assert!(worker.send(WorkerFrame::Branches { branches }));
    client
        .wait_for(|f| {
            matches!(
                f,
                HubFrame::Notice {
                    notice: HubNotice::Observation(Observation::WorkspaceBranches {
                        workspace_id,
                        branches: Observed::AsOf { value, .. } | Observed::Current { value },
                        ..
                    }),
                    ..
                } if workspace_id == &ws && value.checked_out().map(|b| b.name.as_str()) == Some("main")
            )
        })
        .await;

    assert!(worker.send(WorkerFrame::Ask {
        id: AskId::new(7),
        session_id: SessionId::from("s"),
        ask: WorkerAsk::DiffComments,
    }));
    let ans = next_ask_answer(&mut worker).await;
    assert_eq!(ans.answer, AskId::new(7));
    assert!(matches!(ans.outcome, AskOutcome::Response(AskReply::DiffComments(_))), "{ans:?}");
}

async fn answer_dynamic_worker(mut worker: WorkerEnd) {
    while let Some((id, request)) = worker.next_call().await {
        let reply = if matches!(request, WorkerRequest::WatchBranches(_)) {
            Ok(WorkerResponse::Ok)
        } else if matches!(request, WorkerRequest::GitStatus(_)) {
            Ok(WorkerResponse::GitStatus(GitStatus { branch: Some(BranchName::from("feat")), ..GitStatus::default() }))
        } else {
            panic!("unexpected dynamic worker call: {request:?}");
        };
        assert!(worker.reply(id, reply));
    }
}

#[tokio::test]
async fn ensure_worker_uses_in_memory_opener_and_stop_ends_worker_cleanly() {
    let opener: crate::hub::WorkerOpener = Arc::new(|hub, workspace_id, instance_id| {
        let (link, end) = hub.open_in_memory_worker(workspace_id, instance_id)?;
        tokio::spawn(answer_dynamic_worker(end));
        Ok(link)
    });
    let hub = hub_with_workspace(Some(opener));
    let mut client = ClientEnd::greeted(&hub).await;

    let outcome = client.call(2, &ClientRequest::WorkspaceStatus(WorkspaceStatus { id: WorkspaceId::from("w") })).await;
    let ReplyOutcome::Response(ClientResponse::GitStatus(status)) = outcome else {
        panic!("expected GitStatus reply, got {outcome:?}");
    };
    assert_eq!(status.branch, Some(BranchName::from("feat")));

    let link = hub.existing_worker(&WorkspaceId::from("w")).expect("worker registered by ensure_worker");
    timeout(WAIT, link.stop(STOP_GRACE)).await.expect("in-memory stop completed without waiting for grace");
    assert!(!link.is_open());
}
