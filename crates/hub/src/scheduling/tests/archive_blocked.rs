//! Work in the workspace, other than a prompt, that keeps it from being archived.

use protocol::event::{AgentTask, TaskKind};
use protocol::fixtures;
use protocol::model::{Follow, FollowOf, FollowUntil, PullRequestFollow, ToldBy, WorkspaceStatus};
use protocol::worker::sessions::{Execution, WorkerEvent};

use super::bench::{Bench, running};
use crate::store::{ArchiveAfterTurn, StoreError};

type Begins = fn(&Bench);

fn runs(bench: &Bench, chat: &str, execution: Execution) {
    let event = bench.next(chat, WorkerEvent::ExecutionChanged(Box::new(execution)));
    assert_eq!(bench.records(chat, &event).unwrap().0, crate::store::Report::Recorded);
}

fn proposes(bench: &Bench) {
    let mut proposal = fixtures::proposal("decision");
    (proposal.session_id, proposal.workspace_id) = ("s".into(), "w".into());
    bench.store.insert_proposal(&proposal, &"ask".into()).unwrap();
}

fn follows(bench: &Bench) {
    let follow = Follow {
        id: "merge".into(),
        session_id: "s".into(),
        workspace_id: "w".into(),
        call: Some("follow".into()),
        started_at_ms: 1,
        ended: None,
        told_by: ToldBy::Prompt,
        of: FollowOf::PullRequests(PullRequestFollow { number: 7, until: FollowUntil::Merged, watch: None }),
    };
    bench.store.start_follow(&follow).unwrap();
}

fn background() -> Execution {
    Execution { tasks: vec![AgentTask::new("server", TaskKind::Command)], ..running() }
}

const WORK: [(&str, Begins); 4] = [
    ("another chat's turn", |bench| runs(bench, "t", running())),
    ("a background task", |bench| runs(bench, "s", background())),
    ("a follow", follows),
    ("a proposal", proposes),
];

#[tokio::test]
async fn work_that_begins_after_the_request_keeps_the_workspace_and_says_so() {
    for (what, begins) in WORK {
        let bench = Bench::beside_other_chats().await;
        bench.asks_to_archive().unwrap();
        begins(&bench);

        assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Blocked(_))), "{what}");
        assert_eq!(bench.workspace(), WorkspaceStatus::Ready, "{what}");
    }
}

#[tokio::test]
async fn work_already_there_refuses_the_request() {
    for (what, begins) in WORK {
        let bench = Bench::beside_other_chats().await;
        begins(&bench);

        assert!(matches!(bench.asks_to_archive(), Err(StoreError::ArchiveBlocked(_))), "{what}");
        assert_eq!(bench.succeeds(), None, "{what}");
    }
}
