use protocol::client::ErrorCode;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::{self, events};
use protocol::model::{FollowNews, RevisionNumber, Seq, StartedBy, WorkspaceStatus};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::reads::{
    ListWorkspaces, ListedStatus, MessageKind, PartContent, ReadChat, ReadPrompts, ReadTranscript, ReadWorkspace,
    ReadWorkspaceDiff, SearchTranscript, Speaker, TranscriptWindow, TurnEnd,
};

use crate::hub::tests::hub_in;
use crate::store::WorkspacePlacement;
use crate::store::tests::idle_session;

fn all() -> ListWorkspaces {
    ListWorkspaces { status: vec![], started_by_me: false, archived: false, before: None }
}

#[tokio::test]
async fn a_page_starts_after_the_link_even_when_its_workspace_no_longer_matches() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    for i in 0..103 {
        let mut w = fixtures::workspace(&format!("new-{i:03}"));
        w.started_by = StartedBy::Session { session_id: caller.id.clone(), call: None };
        w.status = WorkspaceStatus::Creating;
        hub.store.insert_workspace(&w, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    }
    let query = ListWorkspaces { status: vec![ListedStatus::SettingUp], started_by_me: true, ..all() };
    let first = hub.agent_workspaces(&caller, query.clone()).await.unwrap();
    assert_eq!((first.total, first.matched, first.remaining), (104, 103, 3));
    let boundary = first.workspaces.last().unwrap().workspace.clone();
    let mut w = hub.workspace(&boundary).await.unwrap();
    w.status = WorkspaceStatus::Archived;
    hub.store.seed_update_workspace(&w).unwrap();
    let next = ListWorkspaces { before: Some(boundary), ..query };
    let last = hub.agent_workspaces(&caller, next).await.unwrap();
    assert_eq!((last.total, last.matched, last.remaining), (103, 102, 0));
    let ids: Vec<_> = first.workspaces.iter().chain(&last.workspaces).map(|w| w.workspace.as_str()).collect();
    assert_eq!(ids, (0..103).rev().map(|i| format!("new-{i:03}")).collect::<Vec<_>>());
    let archived = hub.agent_workspaces(&caller, ListWorkspaces { archived: true, ..all() }).await.unwrap();
    assert_eq!(archived.total, 104);
}

#[tokio::test]
async fn a_foreign_workspace_or_chat_is_missing_and_a_diff_cannot_wake_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let mut w = fixtures::workspace("foreign");
    w.project_id = "site".into();
    hub.store.insert_workspace(&w, &WorkspacePlacement::local_checkout("/site"), None).unwrap();
    let mut s = idle_session(1);
    s.session.id = "foreign".into();
    s.session.workspace_id = w.id;
    hub.store.insert_session(&s, None).unwrap();
    let search: SearchTranscript = serde_json::from_value(serde_json::json!({"query":"lost"})).unwrap();
    let mut seen = None;
    for name in ["foreign", "missing"] {
        let list = ListWorkspaces { before: Some(name.into()), ..all() };
        let one = ReadWorkspace { workspace: name.into() };
        let log = TranscriptWindow { chat: name.into(), turns: 1, before: None };
        let diff = ReadWorkspaceDiff { workspace: name.into(), paths: vec![], after: None };
        let errors = [
            hub.agent_workspaces(&caller, list).await.unwrap_err(),
            hub.agent_workspace(&caller, one).await.unwrap_err(),
            hub.agent_chat(&caller, ReadChat { chat: name.into() }).await.unwrap_err(),
            hub.agent_transcript(&caller, ReadTranscript { window: log.clone(), passages: false }).await.unwrap_err(),
            hub.agent_prompts(&caller, ReadPrompts(log)).await.unwrap_err(),
            hub.agent_diff(&caller, diff).await.unwrap_err(),
            hub.agent_search(&caller, SearchTranscript { workspace: Some(name.into()), ..search.clone() })
                .await
                .unwrap_err(),
            hub.agent_search(&caller, SearchTranscript { chat: Some(name.into()), ..search.clone() })
                .await
                .unwrap_err(),
        ];
        for error in &errors {
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        if let Some(prior) = seen.replace(errors.clone()) {
            assert_eq!(prior, errors);
        }
    }
}

#[tokio::test]
async fn a_cut_between_the_final_passage_and_reply_keeps_an_interleaved_prompt_once() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let mut ended = fixtures::turn_ended(TurnOutcome::Success);
    if let EventBody::TurnEnded { result, .. } = &mut ended {
        *result = Some("done".into());
    }
    let mut compact = fixtures::turn_ended(TurnOutcome::Success);
    if let EventBody::TurnEnded { only_compacted, .. } = &mut compact {
        *only_compacted = true;
    }
    for event in [
        events::user_prompt("removed"),
        EventBody::PromptDropped { prompt: Seq::new(1) },
        compact,
        events::user_prompt("go"),
        events::text("a", "progress"),
        events::text("b", "done"),
        events::user_prompt("also this"),
        events::command("tool", "1", "private command", None),
        events::said("1", "private result"),
        events::within("sub", events::text("child", "private child text")),
        ended,
    ] {
        hub.store.append(&caller.id, None, &event, None, None, None).unwrap();
    }
    let window = |before| TranscriptWindow { chat: caller.id.clone(), turns: 2, before };
    let query = |before, passages| ReadTranscript { window: window(before), passages };
    let complete = hub.agent_transcript(&caller, query(None, false)).await.unwrap();
    assert_eq!(complete.turns.len(), 1);
    let parts = &complete.turns[0].parts;
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert!(matches!(&parts[2].content,PartContent::Reply{text} if text=="done"));
    let older = hub.agent_transcript(&caller, query(Some(parts[2].seq), false)).await.unwrap();
    assert_eq!(older.turns[0].end, TurnEnd::AfterWindow);
    let seqs: Vec<_> = older.turns[0].parts.iter().map(|p| p.seq.get()).collect();
    assert_eq!(seqs, [4, 5, 7]);
    let all = hub.agent_transcript(&caller, query(None, true)).await.unwrap();
    assert_eq!(all.turns[0].parts.len(), 4);

    let prompts = hub.agent_prompts(&caller, ReadPrompts(window(None))).await.unwrap();
    let [turn] = prompts.turns.as_slice() else { panic!("{prompts:?}") };
    assert_eq!(turn.parts, parts[..2]);
    assert!(!prompts.earlier);
    let cut = hub.agent_prompts(&caller, ReadPrompts(window(Some(turn.parts[1].seq)))).await.unwrap();
    assert_eq!(cut.turns[0].parts, parts[..1]);
    assert_eq!(cut.turns[0].context_before, turn.context_before);
    assert_eq!(hub.agent_transcript(&caller, query(turn.context_before, false)).await.unwrap(), complete);
}

#[tokio::test]
async fn only_turns_with_the_persons_prompts_or_proposal_answers_count_toward_a_prompt_page() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let prompt = |from| EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("yes"), from };
    let response = PromptFrom::ProposalResponse { proposal: "choice".into(), revision: RevisionNumber(2) };
    let automatic = PromptFrom::Follow {
        follow: "f".into(),
        news: FollowNews::StoppedByPerson { workspace: None, pull_requests: vec![] },
    };
    let ended = || fixtures::turn_ended(TurnOutcome::Success);
    for event in [
        prompt(PromptFrom::Unknown),
        ended(),
        events::user_prompt("first"),
        ended(),
        prompt(PromptFrom::Session { session: "other".into() }),
        ended(),
        prompt(response.clone()),
        events::text("progress", &"x".repeat(20_000)),
        ended(),
        prompt(automatic),
        ended(),
        events::user_prompt("latest"),
        events::text("ongoing", "working"),
    ] {
        hub.store.append(&caller.id, None, &event, None, None, None).unwrap();
    }
    let query = |before| ReadPrompts(TranscriptWindow { chat: caller.id.clone(), turns: 2, before });
    let page = hub.agent_prompts(&caller, query(None)).await.unwrap();
    let [answered, active] = page.turns.as_slice() else { panic!("{page:?}") };
    assert!(page.earlier);
    assert_eq!(active.end, TurnEnd::NotRecorded);
    assert_eq!(active.parts.len(), 1);
    assert_eq!(active.parts[0].seq, Seq::new(12));
    assert_eq!(active.context_before, Some(Seq::new(14)));
    assert_eq!(answered.parts.len(), 1);
    assert!(matches!(&answered.parts[0].content, PartContent::Prompt { from, .. } if *from == response));
    assert_eq!(answered.context_before, Some(Seq::new(10)));
    let search: SearchTranscript = serde_json::from_value(serde_json::json!({"query":"yes"})).unwrap();
    let hits = hub.agent_search(&caller, search).await.unwrap().hits;
    let [answer, sent] = hits.as_slice() else { panic!("{hits:?}") };
    assert_eq!((answer.kind, answer.from), (MessageKind::ProposalResponse, Speaker::Person));
    assert_eq!(Some(answer.context_before), answered.context_before);
    assert_eq!((sent.kind, sent.from), (MessageKind::Prompt, Speaker::Agent));
    let oldest = hub.agent_prompts(&caller, query(Some(answered.parts[0].seq))).await.unwrap();
    assert!(!oldest.earlier);
    let [turn] = oldest.turns.as_slice() else { panic!("{oldest:?}") };
    assert_eq!(turn.parts[0].seq, Seq::new(3));
}

#[tokio::test]
async fn a_failure_belongs_to_the_parent_and_disappears_after_recovery() {
    use protocol::event::{FailureKind, RequestFailure};
    use protocol::worker::reads::{ChatStatus, FailureKind as Why};
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let mut failed = idle_session(10);
    failed.session.id = "failed".into();
    failed.session.reply_outcome = Some(TurnOutcome::Error);
    hub.store.insert_session(&failed, None).unwrap();
    let mut end = fixtures::turn_ended(TurnOutcome::Error);
    if let EventBody::TurnEnded { request_failed, .. } = &mut end {
        *request_failed = true;
    }
    let failure = |message: &str, subagent| EventBody::RequestFailed {
        subagent,
        again: None,
        failure: RequestFailure { message: message.into(), kind: FailureKind::default(), resets_at_ms: None },
    };
    for event in [events::user_prompt("go"), failure("the parent", None), failure("a child", Some("child".into())), end]
    {
        hub.store.append(&failed.session.id, None, &event, None, None, None).unwrap();
    }
    let ask = ReadChat { chat: failed.session.id.clone() };
    let read = hub.agent_chat(&caller, ask.clone()).await.unwrap();
    let reason = read.failure.unwrap();
    assert_eq!(reason.kind, Why::RequestFailed);
    assert_eq!(reason.message.as_deref(), Some("the parent"));
    let mut recovered = idle_session(11);
    recovered.session.id = "recovered".into();
    recovered.session.reply_outcome = Some(TurnOutcome::Success);
    hub.store.insert_session(&recovered, None).unwrap();
    for event in
        [failure("earlier", None), fixtures::turn_ended(TurnOutcome::Error), fixtures::turn_ended(TurnOutcome::Success)]
    {
        hub.store.append(&recovered.session.id, None, &event, None, None, None).unwrap();
    }
    let read = hub.agent_chat(&caller, ReadChat { chat: recovered.session.id }).await.unwrap();
    assert_eq!(read.standing.status, ChatStatus::Idle);
    assert_eq!(read.failure, None);
}

#[tokio::test]
async fn a_workspace_includes_closed_chats_last_while_the_list_only_shows_open_ones() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let mut closed = idle_session(0);
    closed.session.id = "closed".into();
    closed.session.closed_at_ms = Some(22);
    hub.store.insert_session(&closed, None).unwrap();
    let one = hub.agent_workspace(&caller, ReadWorkspace { workspace: caller.workspace_id.clone() }).await.unwrap();
    let list = hub.agent_workspaces(&caller, all()).await.unwrap();
    assert_eq!(one.chats.len(), 2);
    assert_eq!(one.chats[1].standing.closed_at_ms, Some(22));
    assert_eq!(list.workspaces[0].chats, one.chats[..1]);
}
