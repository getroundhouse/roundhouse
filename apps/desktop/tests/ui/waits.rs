#![cfg(test)]

use std::sync::Arc;

use client_core::SubscriptionItem;
use gpui_kit::{SharedString, TestAppContext};
use hub::GithubPullRequestState::{Open, Queued};
use parking_lot::Mutex;
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::turns::OwnTurn;
use protocol::client::HubNotice;
use protocol::client::subscriptions::Subject;
use protocol::event::{AgentTask, EndedTask, EventBody, TaskKind, TaskOutcome};
use protocol::fixtures::{typed_call, typed_result};
use protocol::model::{
    AddressForm, FollowEnd, FollowId, GithubRepositoryId, GithubToken, Linking, Observation, Observed,
    PullRequestNumber, PullRequestSelection, RepoLink, RepoOrigin, RepoUrl, Rev, SessionId, SessionStatus, ToolUseId,
};
use protocol::worker::{PullRequestWaitUntil, ReadPullRequests, ReadWait, StartPullRequestWait};
use serde_json::json;
use test_hub::{GithubAnswer, GithubPullRequests, GithubScript, ScriptedAgents, TestHub};

use crate::support::{Ui, open_on_the_chat};

const TOKEN: &str = "gho_made_up_for_ada";

pub(crate) fn hub_reading_github() -> (TestHub, GithubPullRequests, SessionId) {
    let pull_requests = GithubPullRequests::default();
    pull_requests.set(7, Open);
    let script = GithubScript {
        users: vec![(TOKEN, GithubAnswer::user(1, "ada", None))],
        pull_requests: Some(pull_requests.clone()),
        ..GithubScript::default()
    };
    let hub = TestHub::builder().scripted_agent().github_script(script).build();
    hub.gh().logged_in("ada", TOKEN);
    hub.connect("setup").unwrap().github_account_connect(GithubToken::new(TOKEN), None).unwrap();
    let project = hub.project("signals");
    let url = RepoUrl::try_from("https://github.com/example/project.git".to_string()).unwrap();
    let repository = url.on_github().unwrap();
    let id = GithubRepositoryId::from(format!("R_{repository}"));
    let link = RepoLink::Github { id: id.clone(), by: AddressForm::of(&url) };
    hub.update_project(&project, |r| {
        r.origin = RepoOrigin::Linked { path: "/src/signals".into(), url: url.clone() };
        r.link = Linking::Linked { link: link.clone() };
    });
    let said = protocol::fixtures::github_repository_said(repository.as_str());
    hub.observe(Observation::GithubRepository { id, said: Observed::Current { value: said }, rev: Rev::default() });
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    (hub, pull_requests, chat)
}

fn watch_wait_stopped(
    watcher: client_core::Connection,
    feed: client_core::Subscription,
    agent: ScriptedAgents,
    chat: SessionId,
    wait_id: FollowId,
    task: AgentTask,
) {
    tokio::spawn(async move {
        let mut saw_wait = false;
        while let Ok(item) = feed.items.recv_async().await {
            if let SubscriptionItem::Notice(notice) = item
                && let HubNotice::Session(session) = *notice
                && session.id == chat
            {
                if session.follows.iter().any(|open| open.id == wait_id) {
                    saw_wait = true;
                } else if saw_wait {
                    break;
                }
            }
        }
        drop(watcher);
        let ended = EndedTask { task, outcome: TaskOutcome::Failed, wait: None };
        assert!(agent.own_turn(&chat, OwnTurn::TaskEnded { ended: vec![ended] }, move |mut turn| async move {
            let read = turn.ask_hub(ReadWait { wait: wait_id }).await.unwrap();
            assert_eq!(read.wait.ended.map(|e| e.how), Some(FollowEnd::CalledOffByPerson));
            turn.event(EventBody::AgentTasks { tasks: Vec::new(), stopped: Vec::new() });
            turn.say("The person stopped this wait. Don't start another unless they ask.");
        }));
    });
}

fn script_wait_turn(hub: &TestHub, seven: PullRequestSelection) {
    let watcher = hub.connect("wait-watcher").unwrap();
    let feed = watcher.follow(Subject::Hub).unwrap();
    let watching = Arc::new(Mutex::new(Some((watcher, feed))));
    let agent = hub.agent();
    hub.queue_turn(move |turn| {
        let (seven, agent, watching) = (seven.clone(), agent.clone(), Arc::clone(&watching));
        async move {
            let call = ToolUseId::from(turn.next_id("toolu"));
            let start = StartPullRequestWait {
                pull_requests: seven,
                until: PullRequestWaitUntil::Merged,
                timeout_seconds: None,
                call: Some(call.clone()),
            };
            let started = turn.ask_hub(start).await.unwrap();
            let mcp = Call::Mcp {
                server: "roundhouse".into(),
                tool: "wait_for_pull_requests".into(),
                input: json!({"pull_requests": [7], "until": "merged"}),
            };
            turn.event(EventBody::Assistant {
                message_id: Some(turn.next_id("msg").into()),
                subagent: None,
                model: None,
                blocks: vec![typed_call(call.as_str(), mcp)],
                first_index: None,
            });
            let task = AgentTask {
                description: Some("roundhouse/wait_for_pull_requests".into()),
                call: Some(call.clone()),
                ..AgentTask::new(format!("task_{call}"), TaskKind::Wait)
            };
            turn.event(EventBody::AgentTasks { tasks: vec![task.clone()], stopped: Vec::new() });
            let moved = format!("The task {} was moved to the background.", started.wait.id);
            turn.event(EventBody::AgentUser {
                subagent: None,
                blocks: vec![typed_result(call.as_str(), CallOutput::Words { text: moved }, false)],
            });
            let (watcher, feed) = watching.lock().take().unwrap();
            watch_wait_stopped(watcher, feed, agent, turn.session_id.clone(), started.wait.id, task);
        }
    });
}

fn script_read_turn(hub: &TestHub, seven: PullRequestSelection) {
    hub.queue_turn(move |turn| {
        let seven = seven.clone();
        async move {
            let call = ToolUseId::from(turn.next_id("toolu"));
            let _ = turn.ask_hub(ReadPullRequests { pull_requests: seven }).await.unwrap();
            let mcp = Call::Mcp {
                server: "roundhouse".into(),
                tool: "get_pull_requests".into(),
                input: json!({"pull_requests": [7]}),
            };
            turn.event(EventBody::Assistant {
                message_id: Some(turn.next_id("msg").into()),
                subagent: None,
                model: None,
                blocks: vec![typed_call(call.as_str(), mcp)],
                first_index: None,
            });
            turn.event(EventBody::AgentUser {
                subagent: None,
                blocks: vec![typed_result(call.as_str(), CallOutput::Words { text: "read".into() }, false)],
            });
        }
    });
}

fn script_wait_and_read_turns(hub: &TestHub) {
    let seven = PullRequestSelection::from(PullRequestNumber::try_from(7).unwrap());
    script_wait_turn(hub, seven.clone());
    script_read_turn(hub, seven);
}

#[gpui_kit::test]
fn a_wait_s_line_says_where_its_pull_request_stands_and_stop_calls_it_off(cx: &mut TestAppContext) {
    let (hub, pull_requests, chat) = hub_reading_github();
    script_wait_and_read_turns(&hub);
    let client = hub.connect("test").unwrap();
    let mut ui: Ui<'_> = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the repository's address", |_| {
        client.records().unwrap().projects.iter().any(|project| project.origin.url().is_some())
    });

    ui.paste_text(r#"mcp:wait_for_pull_requests {"pull_requests":[7],"until":"merged"}"#);
    ui.press("enter");
    let waiting = || test_hub::listed_session(&client, &chat).follows.into_iter().next();
    ui.wait("the wait to start", |_| waiting().is_some());
    let wait = waiting().unwrap();
    let text = format!("wait-text/{}", wait.id);
    ui.wait("the line to say it", |ui| ui.shows_label(&text, "Waiting on #7 to merge · 1 check running"));
    // The wait's turn, so the read's below can be told from it.
    ui.wait("the wait's turn to end", |ui| {
        ui.session_status() == Some(SessionStatus::Background) && ui.turn_drawn_to_its_end()
    });
    let waits_turn = ui.reply_seq();

    pull_requests.set(7, Queued);
    ui.paste_text(r#"mcp:get_pull_requests {"pull_requests":[7]}"#);
    ui.press("enter");
    ui.wait("the line to follow", |ui| ui.shows_label(&text, "Waiting on #7 to merge · Running checks in the queue"));
    // The end of the read's turn is drawn above the line and moves it down, so Stop is pressed once it's drawn. The hub
    // reads the pull request by itself too, so the line can move before the chat's record says that turn began.
    ui.wait("the read's turn to end", |ui| {
        ui.session_status() == Some(SessionStatus::Background)
            && ui.reply_seq() > waits_turn
            && ui.turn_drawn_to_its_end()
    });

    let stop = SharedString::from(format!("wait-stop/{}", wait.id));
    ui.click(stop.clone());

    // The hub's record first, then the line, so a wait that never ends says which didn't follow.
    ui.wait("the hub to end the wait", |_| waiting().is_none_or(|open| open.id != wait.id));
    ui.wait("the line to go with the hub's wait", |ui| !ui.has(stop.clone()));
    ui.wait("the agent to hear", |_| {
        let session = test_hub::listed_session(&client, &chat);
        session.status == SessionStatus::Idle && session.background_tasks.is_empty()
    });
    ui.wait("it to say the person stopped it", |ui| ui.assistant_text().contains("The person stopped this wait."));
}
