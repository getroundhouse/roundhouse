use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::replied;
use protocol::fixtures::{mcp, turn_ended};
use protocol::link::Link;
use protocol::model::{Seq, WorkspaceId, WorkspaceStatus};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::support::{Working, problem};
use crate::hub::stand_in_workers::{TIMEOUT, the_agent_says};

fn workspace(w: &Working) -> WorkspaceId {
    w.server.hub.store.get_session(&w.id).unwrap().session.workspace_id
}

async fn request(w: &Working, key: &str) -> Value {
    use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};

    let id = workspace(w);
    let link = Link::Workspace(id.clone()).to_string();
    let headers = mcp::headers("tools/call", Some("archive_workspace"));
    let body = mcp::request("tools/call", &json!({"name":"archive_workspace","arguments":{"workspace":link}}));
    let ask = WorkerAsk::ForwardMcp(ForwardMcp {
        question_run: None,
        key: key.into(),
        headers,
        body: String::from_utf8(body).unwrap(),
    });
    let reply = w.server.hub.answer_ask(&id, &w.server.link, w.id.clone(), ask).await.unwrap();
    let AskReply::Mcp(response) = reply else { panic!("expected an MCP reply") };
    response.body.unwrap()["result"].clone()
}

async fn schedule(w: &Working) -> Value {
    let result = request(w, "archive").await;
    assert_eq!(result["isError"], false, "{result}");
    let message = "This workspace will be archived automatically when you finish this turn.";
    assert_eq!(result["content"], json!([{"type":"text","text":message}]));
    assert_eq!(result["structuredContent"]["after_turn"], message);
    result
}

#[tokio::test]
async fn the_workspace_is_archived_after_the_reply_is_recorded_and_a_retry_never_archives_it_again() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let id = workspace(&w);
    let status = || hub.store.get_workspace(&id).unwrap().status;

    let receipt = schedule(&w).await;
    assert_eq!(status(), WorkspaceStatus::Ready);
    let reply = replied("Merged.", 2, 0.01);
    the_agent_says(hub, &w.asked, &w.id, [reply]).await;
    waiting::task::until(TIMEOUT, "archived", || status() == WorkspaceStatus::Archived).await;
    let seq = hub.store.get_session(&w.id).unwrap().session.reply_seq;
    let events = hub.store.read_events(&w.id, seq, 1, u64::MAX, false).unwrap();
    assert!(matches!(&events[0].body, EventBody::TurnEnded { result: Some(text), .. } if text == "Merged."));

    hub.workspace_restore(id.clone()).await.unwrap();
    assert_eq!(request(&w, "archive").await, receipt);
    assert_eq!(status(), WorkspaceStatus::Ready);
}

async fn send_and_take(w: &Working) {
    let hub = &w.server.hub;
    let (prompt, _) = hub.session_prompt(w.id.clone(), None, Prompt::new("keep working"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "another prompt", || w.asked.prompts_given(&w.id).contains(&prompt)).await;
    the_agent_says(hub, &w.asked, &w.id, [EventBody::PromptTaken { prompt }]).await;
}

#[tokio::test]
async fn sending_or_queuing_a_prompt_cancels_even_if_nothing_is_waiting_at_turn_end() {
    for queued in [false, true] {
        let w = Working::new().await;
        let hub = &w.server.hub;
        let receipt = schedule(&w).await;
        if queued {
            let key = protocol::model::ClientMessageId::from("message");
            hub.session_queue(w.id.clone(), key.clone(), Prompt::new("keep working"), None).await.unwrap();
            assert_eq!(problem(&request(&w, "again").await)["code"], "refused");
            hub.session_unqueue(w.id.clone(), key).await.unwrap();
        } else {
            send_and_take(&w).await;
        }
        assert_eq!(request(&w, "archive").await, receipt);
        the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
        assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
    }
}

#[tokio::test]
async fn a_stop_or_failure_never_archives_even_on_a_later_success() {
    for outcome in [TurnOutcome::Cancelled, TurnOutcome::Error, TurnOutcome::Unknown, TurnOutcome::Success] {
        let w = Working::new().await;
        let hub = &w.server.hub;
        schedule(&w).await;
        if outcome == TurnOutcome::Success {
            // Stop was asked for but the agent finished before hearing about it.
            hub.session_cancel(w.id.clone()).await.unwrap();
        }
        the_agent_says(hub, &w.asked, &w.id, [turn_ended(outcome)]).await;
        assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
        send_and_take(&w).await;
        the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
        assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
    }
}

#[tokio::test]
async fn going_idle_without_an_outcome_cancels_and_a_call_between_turns_is_refused() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    schedule(&w).await;
    let idle = EventBody::AgentState { state: protocol::event::AgentRunState::Idle };
    the_agent_says(hub, &w.asked, &w.id, [idle]).await;
    assert_eq!(problem(&request(&w, "between").await)["code"], "refused");
    send_and_take(&w).await;
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
}

#[tokio::test]
async fn another_chat_at_work_prevents_archiving() {
    use protocol::capability::settings::Settings;
    use protocol::model::AgentKind;

    let w = Working::new().await;
    let hub = &w.server.hub;
    let other = hub.session_create(workspace(&w), AgentKind::Claude, Settings::default(), None).await.unwrap();
    let (prompt, _) = hub.session_prompt(other.id.clone(), None, Prompt::new("look into this"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "sibling started", || w.asked.prompts_given(&other.id).contains(&prompt)).await;
    the_agent_says(hub, &w.asked, &other.id, [EventBody::PromptTaken { prompt }]).await;
    assert_eq!(problem(&request(&w, "archive").await)["code"], "refused");
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    assert!(hub.store.get_session(&other.id).unwrap().session.status.in_turn());
    assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
}

async fn failure(w: &Working) -> String {
    let hub = &w.server.hub;
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    let error = || {
        let events = hub.store.read_events(&w.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
        events
            .into_iter()
            .find_map(|event| {
                let EventBody::Notice { level: protocol::event::NoticeLevel::Error, message, .. } = event.body else {
                    return None;
                };
                Some(message)
            })
            .ok_or("no error in the chat")
    };
    let message = waiting::task::until_ok(TIMEOUT, error).await;
    assert_eq!(hub.store.get_workspace(&workspace(w)).unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(w.asked.prompts_given(&w.id).len(), 1);
    message
}

#[tokio::test]
async fn work_that_starts_in_the_background_after_the_call_keeps_the_workspace_open() {
    use protocol::event::{AgentTask, TaskKind};

    let w = Working::new().await;
    schedule(&w).await;
    let task = AgentTask::new("task", TaskKind::Command);
    let tasks = EventBody::AgentTasks { tasks: vec![task], stopped: vec![] };
    the_agent_says(&w.server.hub, &w.asked, &w.id, [tasks]).await;

    assert!(failure(&w).await.contains("work in progress"));
}

#[tokio::test]
async fn uncommitted_changes_are_kept_and_the_refusal_appears_in_the_chat() {
    use protocol::model::{GitFile, GitStatus};
    use protocol::worker::{WorkerRequest, WorkerResponse};

    use crate::hub::stand_in_workers::answering_first;

    let w = Working::new().await;
    schedule(&w).await;
    answering_first(&w.server.hub, &workspace(&w), &w.asked, |request| {
        let WorkerRequest::GitStatus(_) = request else { return None };
        let file = GitFile { path: "modified".into(), orig_path: None, status: ".M".into() };
        Some(Ok(WorkerResponse::GitStatus(GitStatus { files: vec![file], ..GitStatus::default() })))
    });

    assert!(failure(&w).await.contains("1 uncommitted change"));
    assert!(w.asked.requests(|r| matches!(r, WorkerRequest::RemoveWorkspace(_)).then_some(())).is_empty());
}

#[tokio::test]
async fn a_follow_for_a_merge_keeps_the_workspace_open() {
    use protocol::model::{Follow, FollowOf, FollowUntil, PullRequestFollow, ToldBy};

    let w = Working::new().await;
    let follow = Follow {
        id: "merge".into(),
        session_id: w.id.clone(),
        workspace_id: workspace(&w),
        call: Some("follow".into()),
        started_at_ms: 1,
        ended: None,
        told_by: ToldBy::Queue,
        of: FollowOf::PullRequests(PullRequestFollow { number: 7, until: FollowUntil::Merged, watch: None }),
    };
    let hub = &w.server.hub;
    hub.store.start_follow(&follow).unwrap();
    assert_eq!(problem(&request(&w, "archive").await)["code"], "refused");
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    assert_eq!(hub.store.get_workspace(&workspace(&w)).unwrap().status, WorkspaceStatus::Ready);
    assert!(hub.store.follow(&follow.id).unwrap().ended.is_none());
}

#[tokio::test]
async fn a_proposal_waiting_for_an_answer_keeps_the_workspace_open() {
    let w = Working::new().await;
    schedule(&w).await;
    let mut proposal = protocol::fixtures::proposal("decision");
    proposal.session_id = w.id.clone();
    proposal.workspace_id = workspace(&w);
    w.server.hub.store.insert_proposal(&proposal, &"ask".into()).unwrap();
    assert!(failure(&w).await.contains("proposal"));
}

#[tokio::test]
async fn a_terminal_opened_during_the_reply_prevents_the_archive() {
    let w = Working::new().await;
    schedule(&w).await;
    let mut open = crate::hub::tests::terminal_in_w("terminal");
    open.workspace_id = workspace(&w);
    w.server.hub.terminal_open(open).await.unwrap();
    assert!(failure(&w).await.contains("terminal"));
}

#[tokio::test]
async fn a_hub_reopened_during_the_turn_keeps_the_request_and_claims_the_archive_with_the_reply() {
    use protocol::model::SessionStatus;

    use crate::store::{ArchiveAfterTurn, Move, StatusChange, TurnEdge};

    let w = Working::new().await;
    let receipt = schedule(&w).await;
    let w = w.restarted();
    assert_eq!(request(&w, "archive").await, receipt);
    let store = &w.server.hub.store;
    let change = StatusChange {
        status: SessionStatus::Idle,
        turn: TurnEdge::Ends(Some(TurnOutcome::Success)),
        background_tasks: None,
    };
    let end = turn_ended(TurnOutcome::Success);
    let saved = store.append(&w.id, None, &end, None, None, Some(change.into())).unwrap();
    assert!(matches!(saved.archive, Some(ArchiveAfterTurn::Started(_))));
    assert_eq!(store.get_session(&w.id).unwrap().session.reply_seq, saved.event.seq);
    assert_eq!(store.moves_left().unwrap(), [(workspace(&w), Move::Archive)]);

    let prompt = protocol::fixtures::events::user_prompt("late");
    let refused = store.append(&w.id, None, &prompt, None, None, None);
    assert!(matches!(refused, Err(crate::store::StoreError::NotFound { .. })));
    assert_eq!(store.get_session(&w.id).unwrap().session.last_seq, saved.event.seq);
}
