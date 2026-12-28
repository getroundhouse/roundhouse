use std::sync::Arc;

use protocol::capability::Control;
use protocol::capability::conversation::{HistoryItem, Start};
use protocol::capability::settings::Settings;
use protocol::client::ErrorCode;
use protocol::client::accounts::AccountConnect;
use protocol::client::sessions::{SessionAssignAccount, SessionSwitchAgent};
use protocol::event::{AgentRunState, AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::fixtures::{plan_mode, request_failed, turn_ended};
use protocol::model::{AgentKind, ClientDevice, DraftToKeep, LoginToken, Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AgentSpec, WorkerRequest};

use super::switching::{agents, missing_handoff};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, a_turn, opened, the_agent_says};

async fn fail(hub: &Arc<Hub>, asked: &Asked, id: &SessionId) -> (Seq, AgentSpec) {
    let live = hub.live_session(id).await.unwrap();
    let (prompt, _) = hub.session_prompt(id.clone(), None, Prompt::new("check the tests"), None).await.unwrap();
    live.delivered().await;
    let spec = asked.launches(id).pop().unwrap();
    let mut end = turn_ended(TurnOutcome::Error);
    let EventBody::TurnEnded { request_failed: failed, .. } = &mut end else { unreachable!() };
    *failed = true;
    let events = [opened(&spec.start), EventBody::PromptTaken { prompt }, request_failed("limit", None), end];
    the_agent_says(hub, asked, id, events).await;
    (hub.session_get(id.clone()).await.unwrap().reply_seq, spec)
}

#[tokio::test]
async fn two_clients_retrying_one_failure_start_one_conversation_and_send_continue_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let token = LoginToken::new("synthetic-token".to_owned());
    let connect = AccountConnect { agent: chat.agent, name: "Work".into(), token, account: None };
    let account = hub.account_connect(connect).await.unwrap().id;
    let assign = SessionAssignAccount { id: id.clone(), account: account.clone(), force: false };
    hub.session_assign_account(assign).await.unwrap();
    hub.session_configure(id.clone(), Settings { mode: Some(plan_mode()), ..Settings::default() }).await.unwrap();
    let (reply, old) = fail(&hub, &asked, id).await;
    let device = ClientDevice { id: "d1".into(), name: "Studio".into() };
    hub.session_conversation_start(id.clone(), device).await.unwrap();
    let before = hub.session_draft(id.clone(), DraftToKeep::new("thoughts for later"), None).await.unwrap();
    let live = hub.live_session(id).await.unwrap();

    assert!(!before.interaction.is_typing());
    let (a, b) = tokio::join!(live.retry_fresh(reply), live.retry_fresh(reply));
    let ((Ok(()), Err(e)) | (Err(e), Ok(()))) = (a, b) else { panic!("expected exactly one retry") };
    assert_eq!(e.code, ErrorCode::Conflict);
    live.delivered().await;

    let launches = asked.launches(id);
    let [_, new] = launches.as_slice() else { panic!("expected one restart") };
    assert_ne!(new.run, old.run);
    assert_eq!(new.agent, old.agent);
    assert_eq!(new.settings, old.settings);
    assert_eq!(new.cwd, old.cwd);
    assert!(old.login.is_some());
    assert_eq!(new.login, old.login);
    let Start::Handoff { conversation: Some(fresh), history } = &new.start else { panic!("expected fresh context") };
    assert_ne!(old.start, Start::New { conversation: Some(fresh.clone()) });
    assert_eq!(history, &[HistoryItem::User { text: "check the tests".into() }]);
    let after = hub.session_get(id.clone()).await.unwrap();
    assert_eq!(after.account, Some(account));
    assert_eq!(after.draft, before.draft);
    assert!(after.interaction.is_typing(), "Retry acts like a typed prompt");
    assert!(!after.queue_held);
    let prompts = asked.requests(|r| {
        let WorkerRequest::AgentControl(control) = r else { return None };
        let Control::Prompt { seq, prompt, .. } = &control.control else { return None };
        (control.session_id == *id).then(|| (*seq, prompt.text.clone()))
    });
    assert_eq!(prompts.len(), 2);
    let (seq, text) = &prompts[1];
    assert_eq!(text, "Continue");
    let log = hub.store.read_events(id, *seq, 1, u64::MAX, false).unwrap();
    assert!(matches!(log[0].body, EventBody::UserPrompt { from: PromptFrom::FreshContext, .. }));
    the_agent_says(&hub, &asked, id, [opened(&new.start), EventBody::PromptTaken { prompt: *seq }]).await;
    assert!(hub.store.pending_history(id).unwrap().is_empty());
}

#[tokio::test]
async fn fresh_retry_preserves_background_work_and_a_held_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let (reply, _) = fail(&hub, &asked, id).await;
    let tasks = |tasks| EventBody::AgentTasks { tasks, stopped: Vec::new() };
    the_agent_says(&hub, &asked, id, [tasks(vec![AgentTask::new("t", TaskKind::Command)])]).await;
    assert_eq!(live.retry_fresh(reply).await.unwrap_err().code, ErrorCode::Conflict);
    let idle = EventBody::AgentState { state: AgentRunState::Idle };
    the_agent_says(&hub, &asked, id, [tasks(vec![]), idle]).await;
    let held = hub.session_queue(id.clone(), "later".into(), Prompt::new("next"), None).await.unwrap();
    let refused = live.retry_fresh(reply).await.unwrap_err();
    assert_eq!(refused.message, "send or remove queued prompts first");
    assert!(!held.queued.is_empty());
    assert_eq!(hub.session_get(id.clone()).await.unwrap().queued, held.queued);
    assert!(live.agent_running());
    assert_eq!(asked.launches(id).len(), 1);
}

#[tokio::test]
async fn neither_a_success_nor_a_failure_from_before_an_agent_switch_can_restart_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    a_turn(&hub, &asked, id, Prompt::new("look around"), None).await;
    let success = hub.session_get(id.clone()).await.unwrap();
    assert_eq!(live.retry_fresh(success.reply_seq).await.unwrap_err().code, ErrorCode::Conflict);
    let (reply_seq, _) = fail(&hub, &asked, id).await;
    assert_eq!(live.retry_fresh(success.reply_seq).await.unwrap_err().code, ErrorCode::Conflict);
    let change = SessionSwitchAgent { id: id.clone(), from: chat.agent, to: AgentKind::Codex, reply_seq };
    live.switch_agent(change).await.unwrap();
    assert_eq!(live.retry_fresh(reply_seq).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(asked.launches(id).len(), 1);
}

#[tokio::test]
async fn a_failed_codex_launch_leaves_the_history_pending_but_cannot_send_continue_twice() {
    use protocol::client::ApiError;

    use crate::hub::stand_in_workers::answering_first;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    let chat = hub.session_create(workspace.id.clone(), AgentKind::Codex, Settings::default(), None).await.unwrap();
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let (reply, _) = fail(&hub, &asked, id).await;
    answering_first(&hub, &workspace.id, &asked, |request| {
        matches!(request, WorkerRequest::AgentStart(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "no CLI")))
    });
    live.retry_fresh(reply).await.unwrap();
    live.delivered().await;
    assert!(!live.agent_running());
    assert_eq!(hub.session_get(id.clone()).await.unwrap().retry, None);
    assert_eq!(live.retry_fresh(reply).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(asked.prompts_given(id).len(), 1);

    answering_first(&hub, &workspace.id, &asked, |_| None);
    let next = a_turn(&hub, &asked, id, Prompt::new("what happened?"), None).await;
    let Start::Handoff { conversation: None, history } = next.start else { panic!("lost the fresh conversation") };
    assert_eq!(history, [HistoryItem::User { text: "check the tests".into() }]);
    assert_eq!(asked.prompts_given(id).len(), 2);
}

#[tokio::test]
async fn an_old_worker_keeps_its_running_agent_and_receives_no_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = missing_handoff(dir.path(), true);
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let (reply, _) = fail(&hub, &asked, id).await;
    let live = hub.live_session(id).await.unwrap();

    let refused = live.retry_fresh(reply).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unsupported);
    assert!(live.agent_running());
    assert_eq!(asked.launches(id).len(), 1);
    assert_eq!(asked.prompts_given(id).len(), 1);
}

#[tokio::test]
async fn agents_that_choose_their_own_id_get_history_once_then_resume_the_new_conversation() {
    for agent in [AgentKind::Codex, AgentKind::Antigravity] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = agents(dir.path());
        let (workspace, _) = a_chat(&hub).await;
        let chat = hub.session_create(workspace.id, agent, Settings::default(), None).await.unwrap();
        let id = &chat.id;
        let live = hub.live_session(id).await.unwrap();
        let (reply, _) = fail(&hub, &asked, id).await;
        live.retry_fresh(reply).await.unwrap();
        live.delivered().await;

        let retry = asked.launches(id).pop().unwrap();
        let Start::Handoff { conversation: None, history } = retry.start else {
            panic!("expected history for {agent:?}")
        };
        assert_eq!(retry.agent, agent);
        assert_eq!(history, [HistoryItem::User { text: "check the tests".into() }]);
        let conversation = protocol::model::AgentSessionId::from("fresh");
        let events = [
            protocol::fixtures::conversation_opened(conversation.clone()),
            EventBody::PromptTaken { prompt: asked.prompts_given(id)[1] },
            turn_ended(TurnOutcome::Success),
        ];
        the_agent_says(&hub, &asked, id, events).await;
        live.restart_agent(retry.run, false).await.unwrap();
        assert_eq!(asked.launches(id).last().unwrap().start, Start::Resume { conversation });
    }
}
