use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{DiffComment, DiffSide, HubSettingsChange, Rev, Seq, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::{AskReply, DiffComments, ServeTools, ToolsServing, WorkerAsk, WorkerRequest, WorkerResponse};

use crate::hub::stand_in_workers::{
    TIMEOUT, a_chat, a_turn, hub_whose_stand_ins_answer_first, hub_with_stand_in_workers,
};
use crate::hub::tests::{described, hub_in};
use crate::store::Made;
use crate::worker_link::WorkerLink;

#[tokio::test]
async fn a_worker_is_refused_what_it_asks_for_a_chat_in_another_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let w = hub.store.get_workspace(&"w".into()).unwrap();
    let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
    hub.store.insert_workspace(&other, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();

    let link = WorkerLink::unconnected();

    let refused = hub.answer_ask(&"v".into(), &link, "s".into(), WorkerAsk::PullRequest).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::NotFound, "{refused:?}");
}

#[tokio::test]
async fn a_worker_asking_for_the_diffs_comments_hears_its_own_workspaces_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let w = hub.store.get_workspace(&"w".into()).unwrap();
    let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
    hub.store.insert_workspace(&other, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    // Kept by the store, so each says when it was made, rather than two in the same millisecond going by their IDs.
    let add = |id: &str, workspace: &str, created_at_ms: i64| {
        let comment = DiffComment {
            id: id.into(),
            workspace_id: workspace.into(),
            path: "a.rs".into(),
            side: DiffSide::New,
            line: 3,
            range: None,
            text: format!("Comment {id}"),
            created_at_ms,
            rev: Rev::default(),
        };
        let Made::New(made) = hub.store.add_comment(&comment, None).unwrap().made else { panic!("{id} is new") };
        made
    };
    let second = add("c2", "w", 20);
    add("c3", "v", 15);
    let first = add("c1", "w", 10);
    let link = WorkerLink::unconnected();

    let answered = hub.answer_ask(&"w".into(), &link, "s".into(), WorkerAsk::DiffComments).await.unwrap();

    assert_eq!(answered, AskReply::DiffComments(DiffComments { comments: vec![first, second] }));
}

#[tokio::test]
async fn an_ask_from_a_newer_worker_is_refused_as_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = WorkerLink::unconnected();

    let refused = hub.answer_ask(&"w".into(), &link, "s".into(), WorkerAsk::Unknown).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Unsupported);
}

type AskedFor = Arc<Mutex<Vec<Option<u16>>>>;

fn serving_on(port: u16) -> (Arc<WorkerLink>, AskedFor) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    let link = WorkerLink::answering(move |request| {
        let WorkerRequest::ServeTools(ServeTools { port: wanted }) = request else {
            return Some(Ok(WorkerResponse::Ok));
        };
        kept.lock().push(wanted);
        Some(Ok(WorkerResponse::ToolsServing(ToolsServing { port })))
    });
    (link, asked)
}

#[tokio::test]
async fn a_worker_is_asked_for_the_port_its_tools_were_last_on_and_a_session_keeps_its_token() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (first, _) = serving_on(4100);
    let token = hub.tools_for(&"w".into(), &"s".into(), &first).await.unwrap();
    let (next, asked) = serving_on(4200);

    let again = hub.tools_for(&"w".into(), &"s".into(), &next).await.unwrap();
    hub.tools_for(&"w".into(), &"s".into(), &next).await.unwrap();

    assert_eq!(*asked.lock(), [Some(4100), Some(4200)], "the port it was on, then the one it's on since");
    assert_eq!(again, token);
}

#[tokio::test(start_paused = true)]
async fn a_worker_that_doesnt_serve_its_tools_fails_each_launch_and_is_asked_again_for_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let refusal = || ApiError::new(ErrorCode::Worker, "the worker is shutting down");
    for (refuses, said) in [(false, "didn't answer within 10s"), (true, "the worker is shutting down")] {
        let asked = Arc::new(Mutex::new(0));
        let counted = asked.clone();
        let link = WorkerLink::answering(move |_| {
            *counted.lock() += 1;
            refuses.then(|| Err(refusal()))
        });

        let first = hub.tools_for(&"w".into(), &"s".into(), &link).await.unwrap_err();
        let next = hub.tools_for(&"w".into(), &"s".into(), &link).await.unwrap_err();

        for failed in [first, next] {
            assert!(failed.message.starts_with("the worker didn't serve Roundhouse's tools: "), "{failed:?}");
            assert!(failed.message.ends_with(said), "{failed:?}");
        }
        assert_eq!(*asked.lock(), 2, "asked again, refusing: {refuses}");
    }
}

/// The prompt never reaches an agent, and the next prompt asks the worker again.
#[tokio::test]
async fn a_chat_whose_worker_doesnt_serve_its_tools_says_why_its_agent_didnt_start() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_whose_stand_ins_answer_first(dir.path(), vec![described()], |request| {
        let WorkerRequest::ServeTools(_) = request else { return None };
        Some(Err(ApiError::new(ErrorCode::Worker, "the worker is shutting down")))
    });
    let (_, chat) = a_chat(&hub).await;
    let served = || asked.requests(|request| matches!(request, WorkerRequest::ServeTools(_)).then_some(())).len();

    for prompt in ["first", "next"] {
        let (seq, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new(prompt), None).await.unwrap();
        let said = || {
            let log = hub.store.read_events(&chat.id, Seq::FIRST, 1000, u64::MAX, false).unwrap();
            let dropped = log.iter().any(|e| e.body == EventBody::PromptDropped { prompt: seq });
            let why = log.into_iter().filter(|e| e.seq > seq).find_map(|e| {
                let EventBody::AgentExited { reason: ExitReason::StartFailed, stderr_tail, .. } = e.body else {
                    return None;
                };
                Some(stderr_tail)
            });
            why.filter(|_| dropped).ok_or(format!("{prompt} wasn't dropped with why"))
        };

        let why = waiting::task::until_ok(TIMEOUT, said).await;

        assert_eq!(why, ["the worker didn't serve Roundhouse's tools: the worker is shutting down"], "{prompt}");
    }
    assert_eq!(served(), 2, "asked again for the next prompt");
    assert!(asked.launches(&chat.id).is_empty(), "no agent started without its tools");
}

/// A running agent keeps the tools it was launched with, so only one launched after a setting changed has them or not.
/// Turning computer use off reaches one still running through the ask before each call. *Unconfirmed:* the browser's
/// decision record leaves giving its tools to agents already running to later.
#[tokio::test]
async fn an_agent_is_given_the_browsers_and_the_computers_tools_only_if_its_launched_while_each_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let turned = [(false, false), (true, false), (false, true), (false, false)];
    let mut given = Vec::new();

    for (browser, computer) in turned {
        let on = HubSettingsChange { browser_on: Some(browser), computer_on: Some(computer), ..Default::default() };
        hub.hub_configure(on).await.unwrap();
        let (_, chat) = a_chat(&hub).await;
        let spec = a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await;
        given.push((spec.browser, spec.computer));
    }
    hub.browser.stop().await;

    assert_eq!(given, turned);
}

#[tokio::test]
async fn a_codex_chat_gets_codex_apps_only_while_the_setting_is_on_and_other_agents_never_do() {
    let dir = tempfile::tempdir().unwrap();
    let codex = protocol::model::AgentDescription {
        kind: protocol::model::AgentKind::Codex,
        name: "Codex".into(),
        ..described()
    };
    let (hub, asked) = hub_whose_stand_ins_answer_first(dir.path(), vec![described(), codex], |_| None);
    let (workspace, claude_off) = a_chat(&hub).await;
    let defaults = protocol::capability::settings::Settings::default();
    let codex_off = hub
        .session_create(workspace.id.clone(), protocol::model::AgentKind::Codex, defaults.clone(), None)
        .await
        .unwrap();

    let off = [
        a_turn(&hub, &asked, &codex_off.id, Prompt::new("hi"), None).await.codex_apps,
        a_turn(&hub, &asked, &claude_off.id, Prompt::new("hi"), None).await.codex_apps,
    ];
    hub.hub_configure(HubSettingsChange { codex_apps_on: Some(true), ..Default::default() }).await.unwrap();
    let codex_on = hub
        .session_create(workspace.id.clone(), protocol::model::AgentKind::Codex, defaults.clone(), None)
        .await
        .unwrap();
    let claude_on =
        hub.session_create(workspace.id.clone(), protocol::model::AgentKind::Claude, defaults, None).await.unwrap();
    let on = [
        a_turn(&hub, &asked, &codex_on.id, Prompt::new("hi"), None).await.codex_apps,
        a_turn(&hub, &asked, &claude_on.id, Prompt::new("hi"), None).await.codex_apps,
    ];

    assert_eq!(off, [false, false]);
    assert_eq!(on, [true, false]);
}
