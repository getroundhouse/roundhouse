use std::sync::Arc;

use protocol::capability::conversation::{ConversationIds, HistoryFormat, HistoryItem, Resume, Start};
use protocol::capability::settings::Settings;
use protocol::client::ErrorCode;
use protocol::client::machines::ChooseLocalCli;
use protocol::client::sessions::SessionSwitchAgent;
use protocol::event::{AgentTask, ContentBlock, EventBody, TaskKind};
use protocol::model::{AgentKind, CliSource, Session};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, a_turn, hub_whose_stand_ins_answer_first, the_agent_says};
use crate::hub::tests::described;

pub(super) fn agents(dir: &std::path::Path) -> (Arc<Hub>, Arc<Asked>) {
    hub_whose_stand_ins_answer_first(dir, descriptions(), |_| None)
}

fn descriptions() -> Vec<protocol::model::AgentDescription> {
    let mut claude = described();
    claude.capabilities.conversation.handoff = Some(HistoryFormat::Messages);
    claude.capabilities.conversation.resume = Some(Resume { ids: ConversationIds::Given });
    let mut codex = claude.clone();
    codex.name = "Codex".into();
    codex.kind = AgentKind::Codex;
    codex.capabilities.conversation.resume = Some(Resume { ids: ConversationIds::Chosen });
    let mut text = codex.clone();
    text.name = "Antigravity".into();
    text.kind = AgentKind::Antigravity;
    text.capabilities.conversation.handoff = Some(HistoryFormat::Text);
    vec![claude, codex, text]
}

fn choose(chat: &Session, to: AgentKind) -> SessionSwitchAgent {
    SessionSwitchAgent { id: chat.id.clone(), from: chat.agent, to, reply_seq: chat.reply_seq }
}

#[tokio::test]
async fn switching_back_starts_fresh_with_both_agents_work_and_keeps_the_mode() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let settings = Settings { mode: Some(protocol::fixtures::plan_mode()), ..Settings::default() };
    hub.session_configure(id.clone(), settings).await.unwrap();
    let first = a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    hub.choose_local_cli(ChooseLocalCli { agent: AgentKind::Codex, source: CliSource::System }).await.unwrap();
    let before = hub.session_get(id.clone()).await.unwrap();
    let switched = live.switch_agent(choose(&before, AgentKind::Codex)).await.unwrap();
    assert_eq!(switched.agent, AgentKind::Codex);
    assert!(switched.mode.plan);
    assert!(switched.agent_capabilities.is_none());
    assert_eq!(switched.agent_opened, Some(false));
    assert_eq!(asked.launches(id).len(), 1);
    let codex = a_turn(&hub, &asked, id, Prompt::new("review"), None).await;
    assert_eq!(codex.cli_source, CliSource::System);
    let user = |text: &str| HistoryItem::User { text: text.to_owned() };
    assert_eq!(codex.start, Start::Handoff { conversation: None, history: vec![user("plan")] });
    let answer = ContentBlock::Text { text: "keep the timeout".into(), images: Vec::new() };
    let private = ContentBlock::Thinking { text: "private".into() };
    let said = EventBody::Assistant {
        subagent: None,
        blocks: vec![private, answer],
        message_id: None,
        first_index: None,
        model: None,
    };
    the_agent_says(&hub, &asked, id, [said]).await;
    let now = hub.session_get(id.clone()).await.unwrap();
    live.switch_agent(choose(&now, AgentKind::Claude)).await.unwrap();
    let back = a_turn(&hub, &asked, id, Prompt::new("continue"), None).await;
    assert_eq!(back.cli_source, CliSource::Managed);
    let Start::Handoff { conversation: Some(new), history } = back.start else { panic!("expected a fresh fork") };
    assert_ne!(first.start, Start::New { conversation: Some(new.clone()) });
    assert_eq!(history, [user("plan"), user("review"), HistoryItem::Assistant { text: "keep the timeout".into() }]);
    live.restart_agent(back.run, false).await.unwrap();
    assert_eq!(asked.launches(id).last().unwrap().start, Start::Resume { conversation: new });
}

#[tokio::test]
async fn switching_twice_before_sending_and_reloading_launches_only_the_last_choice_with_the_history_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let first = a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let live = hub.live_session(id).await.unwrap();
    let before = hub.session_get(id.clone()).await.unwrap();
    let next = live.switch_agent(choose(&before, AgentKind::Codex)).await.unwrap();
    live.switch_agent(choose(&next, AgentKind::Claude)).await.unwrap();
    live.end().await;
    hub.sessions.lock().live.remove(id);
    assert_eq!(asked.launches(id).len(), 1);

    let last = a_turn(&hub, &asked, id, Prompt::new("review"), None).await;
    assert_eq!(asked.launches(id).len(), 2);
    assert_eq!(last.agent, AgentKind::Claude);
    let Start::New { conversation: Some(old) } = first.start else { panic!("missing initial ID") };
    let Start::Handoff { conversation: Some(new), history } = last.start else { panic!("missing history") };
    assert_ne!(old, new);
    assert_eq!(history, [HistoryItem::User { text: "plan".into() }]);
}

#[tokio::test]
async fn switching_refuses_a_stale_choice_or_work_in_progress_without_stopping_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let switch = |s: &Session| live.switch_agent(choose(s, AgentKind::Codex));
    let stale = switch(&chat).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(stale.message, "the chat has changed since you chose the agent");
    let now = hub.session_get(id.clone()).await.unwrap();
    let tasks = |tasks| EventBody::AgentTasks { tasks, stopped: Vec::new() };
    the_agent_says(&hub, &asked, id, [tasks(vec![AgentTask::new("t", TaskKind::Command)])]).await;
    let background = switch(&now).await.unwrap_err();
    assert_eq!(background.code, ErrorCode::Conflict);
    assert_eq!(background.message, "wait for background work to finish");
    the_agent_says(&hub, &asked, id, [tasks(Vec::new())]).await;
    hub.session_prompt(id.clone(), None, Prompt::new("work"), None).await.unwrap();
    let turn = switch(&now).await.unwrap_err();
    assert_eq!(turn.code, ErrorCode::Conflict);
    assert_eq!(turn.message, "try again when this turn ends");
    assert!(live.agent_running());
    assert_eq!(live.agent(), AgentKind::Claude);
    assert_eq!(asked.launches(id).len(), 1);
}

#[tokio::test]
async fn a_prompt_arriving_while_the_old_run_stops_keeps_its_original_agent() {
    use protocol::worker::{WorkerRequest, WorkerResponse};
    use tokio::sync::oneshot;

    use crate::hub::stand_in_workers::{TIMEOUT, answering_first_in_time};
    use crate::worker_link::Answer;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let id = &chat.id;
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let live = hub.live_session(id).await.unwrap();
    let current = hub.session_get(id.clone()).await.unwrap();
    let (stopping, stopped) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    let gate = parking_lot::Mutex::new(Some((stopping, wait)));
    answering_first_in_time(&hub, &workspace.id, &asked, move |request| {
        let WorkerRequest::AgentStop(_) = request else { return None };
        let (stopping, wait) = gate.lock().take()?;
        stopping.send(()).unwrap();
        Some(Answer::Later(wait))
    });
    let switching = tokio::spawn(async move { live.switch_agent(choose(&current, AgentKind::Codex)).await });
    tokio::time::timeout(TIMEOUT, stopped).await.unwrap().unwrap();
    let (seq, _) = hub.session_prompt(id.clone(), None, Prompt::new("review"), None).await.unwrap();
    release.send(Ok(WorkerResponse::Ok)).unwrap();
    assert_eq!(switching.await.unwrap().unwrap_err().code, ErrorCode::Conflict);
    hub.live_session(id).await.unwrap().delivered().await;
    assert_eq!(asked.prompts_given(id).last(), Some(&seq));
    assert_eq!(asked.launches(id).last().unwrap().agent, AgentKind::Claude);
}

#[tokio::test]
async fn history_survives_a_restart_until_the_agent_takes_the_first_prompt() {
    for agent in AgentKind::ALL {
        retry_after_opening(agent).await;
    }
}

async fn retry_after_opening(agent: AgentKind) {
    use crate::hub::stand_in_workers::opened;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let live = hub.live_session(id).await.unwrap();
    let before = hub.session_get(id.clone()).await.unwrap();
    let before = if agent == before.agent {
        live.switch_agent(choose(&before, AgentKind::Codex)).await.unwrap()
    } else {
        before
    };
    live.switch_agent(choose(&before, agent)).await.unwrap();
    let (seq, _) = hub.session_prompt(id.clone(), None, Prompt::new("first"), None).await.unwrap();
    live.delivered().await;
    let initial = asked.launches(id).pop().unwrap();
    let Start::Handoff { conversation: first, history } = &initial.start else { panic!("missing history") };
    assert_eq!(history, &[HistoryItem::User { text: "plan".into() }]);
    let exit = EventBody::AgentExited {
        reason: protocol::event::ExitReason::Requested,
        code: None,
        signal: Some(15),
        stderr_tail: vec![],
    };
    the_agent_says(&hub, &asked, id, [opened(&initial.start), EventBody::PromptDropped { prompt: seq }, exit]).await;
    let retry = a_turn(&hub, &asked, id, Prompt::new("retry"), None).await;
    assert_ne!(initial.run, retry.run);
    let Start::Handoff { conversation: next, history: resent } = &retry.start else {
        panic!("lost history for {agent:?}")
    };
    assert_eq!(resent, history);
    assert_eq!(next.is_some(), agent == AgentKind::Claude);
    if next.is_some() {
        assert_ne!(first, next);
    }
    live.restart_agent(retry.run, false).await.unwrap();
    assert!(matches!(asked.launches(id).last().unwrap().start, Start::Resume { .. }));
}

#[tokio::test]
async fn a_held_queue_cannot_be_silently_moved_to_another_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    hub.store.hold_queue(id).unwrap();
    let queued = hub.session_queue(id.clone(), "next".into(), Prompt::new("queued"), None).await.unwrap();
    assert!(!queued.queued.is_empty());
    let live = hub.live_session(id).await.unwrap();
    let error = live.switch_agent(choose(&queued, AgentKind::Codex)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.message, "send or remove queued prompts first");
    assert_eq!(hub.session_get(id.clone()).await.unwrap().queued, queued.queued);
}

#[tokio::test]
async fn switching_back_after_a_failed_start_or_an_unexpected_exit_never_replays_a_dropped_prompt() {
    use protocol::client::ApiError;
    use protocol::event::ExitReason;
    use protocol::model::SessionStatus;
    use protocol::worker::WorkerRequest;

    use crate::hub::stand_in_workers::{answering_first, opened};
    for failed_start in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = agents(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let id = &chat.id;
        a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
        let live = hub.live_session(id).await.unwrap();
        let before = hub.session_get(id.clone()).await.unwrap();
        live.switch_agent(choose(&before, AgentKind::Codex)).await.unwrap();
        if failed_start {
            answering_first(&hub, &workspace.id, &asked, |request| {
                let WorkerRequest::AgentStart(spec) = request else { return None };
                (spec.agent == AgentKind::Codex).then(|| Err(ApiError::new(ErrorCode::Worker, "no CLI")))
            });
        }
        let (prompt, _) = hub.session_prompt(id.clone(), None, Prompt::new("work"), None).await.unwrap();
        live.delivered().await;
        if !failed_start {
            let start = asked.launches(id).pop().unwrap().start;
            let exit = EventBody::AgentExited {
                reason: ExitReason::Unexpected,
                code: Some(1),
                signal: None,
                stderr_tail: vec![],
            };
            the_agent_says(&hub, &asked, id, [opened(&start), EventBody::PromptTaken { prompt }, exit]).await;
        }
        let stopped = hub.session_get(id.clone()).await.unwrap();
        assert_eq!(stopped.status, SessionStatus::Interrupted);
        assert!(!live.agent_running());
        live.switch_agent(choose(&stopped, AgentKind::Claude)).await.unwrap();
        let back = a_turn(&hub, &asked, id, Prompt::new("continue"), None).await;
        let Start::Handoff { history, .. } = back.start else { panic!("lost previous work") };
        let mut expected = vec![HistoryItem::User { text: "plan".into() }];
        if !failed_start {
            expected.push(HistoryItem::User { text: "work".into() });
        }
        assert_eq!(history, expected);
    }
}

pub(super) fn missing_handoff(dir: &std::path::Path, older_worker: bool) -> (Arc<Hub>, Arc<Asked>) {
    use protocol::worker::{HelloReply, WorkerRequest, WorkerResponse};
    let mut agents = descriptions();
    if !older_worker {
        agents[1].capabilities.conversation.handoff = None;
    }
    hub_whose_stand_ins_answer_first(dir, agents, move |request| {
        let WorkerRequest::Hello(hello) = request else { return None };
        older_worker.then(|| {
            Ok(WorkerResponse::Hello(HelloReply {
                protocol_version: hello.protocol_version,
                streams: false,
                durable_retries_v1: false,
                build: None,
                reports_what_it_holds: true,
                takes_history: Vec::new(),
            }))
        })
    })
}

#[tokio::test]
async fn an_older_worker_or_an_agent_without_handoff_support_cannot_take_over() {
    for older_worker in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = missing_handoff(dir.path(), older_worker);
        let (_, chat) = a_chat(&hub).await;
        let id = &chat.id;
        a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
        let live = hub.live_session(id).await.unwrap();
        let current = hub.session_get(id.clone()).await.unwrap();
        let error = live.switch_agent(choose(&current, AgentKind::Codex)).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains(if older_worker { "worker" } else { "agent" }));
        assert!(live.agent_running());
        assert_eq!(live.agent(), AgentKind::Claude);
    }
}

#[tokio::test]
async fn each_turn_keeps_its_agent_before_and_after_switches_on_the_same_or_a_later_page() {
    use protocol::model::{Place, Seq};

    use crate::store::Places;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let turns = |events: Vec<protocol::event::SessionEvent>| {
        events.into_iter().filter_map(|e| e.answered_by).collect::<Vec<_>>()
    };
    let page = |through| {
        let places = Places { subagent: None, from: Place::FIRST, through };
        turns(hub.store.read_places(id, places, 100, u64::MAX, false).unwrap().0)
    };
    let mut ends = Vec::new();
    for agent in AgentKind::ALL {
        let before = hub.session_get(id.clone()).await.unwrap();
        if before.agent != agent {
            live.switch_agent(choose(&before, agent)).await.unwrap();
        }
        a_turn(&hub, &asked, id, Prompt::new("answer"), None).await;
        ends.push(hub.session_get(id.clone()).await.unwrap().reply_seq);
        assert_eq!(page(None), AgentKind::ALL[..ends.len()]);
    }
    for (i, end) in ends.into_iter().enumerate() {
        assert_eq!(page(Some(end)), AgentKind::ALL[..=i]);
    }
    assert_eq!(turns(hub.store.read_events(id, Seq::FIRST, 100, u64::MAX, false).unwrap()), AgentKind::ALL);
}

#[tokio::test]
async fn a_login_with_no_usage_to_spare_refuses_the_switch_before_stopping_the_agent() {
    use protocol::client::accounts::{AccountConnect, AccountSetAutomatic, AccountSetReserve};
    use protocol::model::{LoginToken, Reserve};

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let live = hub.live_session(id).await.unwrap();
    let current = hub.session_get(id.clone()).await.unwrap();
    let agent = AgentKind::Codex;
    let token = LoginToken::new("work-token".to_owned());
    let account =
        hub.account_connect(AccountConnect { agent, name: "Work".into(), token, account: None }).await.unwrap().id;
    hub.account_set_reserve(AccountSetReserve { account, reserve: Some(Reserve::ALL) }).await.unwrap();
    hub.account_set_automatic(AccountSetAutomatic { agent }).await.unwrap();
    let error = live.switch_agent(choose(&current, agent)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.message, crate::logins::NO_ACCOUNT_TO_SPARE);
    assert!(live.agent_running());
    assert_eq!(live.agent(), AgentKind::Claude);
}

#[tokio::test]
async fn a_stop_waiting_for_reconnection_cannot_reach_the_next_agent() {
    use crate::hub::carrying_on::Cause;

    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = agents(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let live = hub.live_session(&chat.id).await.unwrap();
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, None);
    let switch = || live.switch_agent(choose(&chat, AgentKind::Codex));
    assert!(!live.agent_running());
    let unreachable = switch().await.unwrap_err();
    assert_eq!(unreachable.code, ErrorCode::Conflict);
    assert_eq!(unreachable.message, "the agent's machine can't be reached");
    hub.session_cancel(chat.id.clone()).await.unwrap();
    let error = switch().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.message, "wait for the agent to stop");
    hub.disconnected.clear(&workspace.id);
    live.delivered().await;
    assert_eq!(switch().await.unwrap().agent, AgentKind::Codex);
}
