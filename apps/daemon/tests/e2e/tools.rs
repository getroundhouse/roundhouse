#![cfg(test)]

use client_core::{Connection, IdleStop, stop_hub_if_idle};
use hub::GithubPullRequestState::{Failed, Open, Passed};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{DiffSide, Follow, SessionId, SessionStatus, ToldBy, WorkspaceId};
use protocol::prompt::PromptFrom;
use serde_json::{Value, json};

use crate::support::github::{StandInGithub, workspace_on_github};
use crate::support::{
    TestDaemon, calls, is_alive, latest_started_pid, parent_of, read_all, started_pid, wait_for_status,
    wait_for_turn_end, wait_until,
};

const READ: &str = r#"mcp:get_pull_requests {"pull_requests":[7]}"#;
const FOLLOW: &str = r#"mcp:follow_pull_requests {"pull_requests":[7],"until":"required_checks"}"#;

/// Read rather than compared as text, since a hub started again in a run of every package's tests can be a build with
/// other features, which writes the same file with its keys in another order.
fn last_told(daemon: &TestDaemon) -> (String, String) {
    let told: serde_json::Value =
        serde_json::from_slice(&std::fs::read(daemon.agent_state().join("last-mcp-config")).unwrap()).unwrap();
    let server = &told["mcpServers"]["roundhouse"];
    (server["url"].as_str().unwrap().to_string(), server["headers"]["Authorization"].as_str().unwrap().to_string())
}

/// Discover the server through the HTTP endpoint and token the running agent already has.
pub(crate) fn roundhouse_version(daemon: &TestDaemon) -> String {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;

    use crate::support::TIMEOUT;

    let (url, authorization) = last_told(daemon);
    let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let mut stream = TcpStream::connect_timeout(&host.parse().unwrap(), TIMEOUT).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    let body = protocol::fixtures::mcp::request("server/discover", &json!({}));
    write!(
        stream,
        "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: {authorization}\r\n\
        Content-Type: application/json\r\nMcp-Method: server/discover\r\nMcp-Protocol-Version: {}\r\n\
        Content-Length: {}\r\nConnection: close\r\n\r\n",
        protocol::mcp::VERSION,
        body.len()
    )
    .unwrap();
    stream.write_all(&body).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let (_, body) = reply.split_once("\r\n\r\n").unwrap();
    let message: Value = serde_json::from_str(body).unwrap();
    message["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["version"].as_str().unwrap().to_owned()
}

#[test]
fn an_agent_asking_where_its_pull_request_stands_hears_what_the_hub_read_from_github() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (_, chat) = workspace_on_github(&daemon, &client);

    let answered = calls::run(&client, &chat.id, &format!("mcp:get_project {{}};{READ}"), 1);

    let [(project, false), (text, false)] = answered.as_slice() else { panic!("project and PR reads: {answered:?}") };
    let project = serde_json::from_str::<Value>(project).unwrap();
    assert!(project["current_repository"].is_string());
    assert_eq!(project["current_repository"], project["repositories"][0]["name"]);
    let read = serde_json::from_str::<Value>(text).unwrap();
    let pr = &read["pull_requests"][0];
    assert_eq!(pr["url"], "https://github.com/example/project/pull/7");
    assert_eq!(pr["number"], 7);
    assert_eq!(pr["title"], "Change 7");
    assert!(pr.get("summary").is_none());
    assert!(read["observed_at"].as_str().unwrap().ends_with('Z'));
}

#[test]
fn an_agent_reading_the_diffs_comments_hears_each_one_the_person_left() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    client.comment_add(&workspace.id, "a.txt", DiffSide::New, 2, "Why this word?", None).unwrap();

    let answered = calls::run(&client, &chat.id, "mcp:get_diff_comments {}", 1);

    let [(text, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        json!({"comments":[{"path":"a.txt","side":"new","line":2,"text":"Why this word?"}]})
    );
}

#[test]
fn an_agent_started_after_the_hub_restarts_reaches_the_tools_where_it_did_with_the_same_token() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (mut daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (_, chat) = workspace_on_github(&daemon, &client);
    let answered = calls::run(&client, &chat.id, READ, 1);
    assert!(!answered[0].1, "{answered:?}");
    let before = last_told(&daemon);
    let worker = parent_of(started_pid(&wait_for_turn_end(&client, &chat.id, 1)).unwrap());

    // As when the machine goes down, so a new worker starts, and its port is the one to have again.
    daemon.kill_hub_and_workers();
    wait_until("the worker to exit", || !is_alive(worker));
    daemon.start_hub();
    let client = daemon.client();
    let answered = calls::run(&client, &chat.id, READ, 2);

    assert_eq!(last_told(&daemon), before, "the same address and token");
    let [(text, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    assert_eq!(serde_json::from_str::<Value>(text).unwrap()["pull_requests"][0]["title"], "Change 7");
}

#[test]
fn the_agent_the_next_hub_carries_on_with_reaches_the_tools_as_it_did() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (mut daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (_, chat) = workspace_on_github(&daemon, &client);
    let answered = calls::run(&client, &chat.id, READ, 1);
    assert!(!answered[0].1, "{answered:?}");
    let agent = started_pid(&wait_for_turn_end(&client, &chat.id, 1)).unwrap();
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let answered = calls::run(&client, &chat.id, READ, 2);

    let [(text, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    assert_eq!(serde_json::from_str::<Value>(text).unwrap()["pull_requests"][0]["title"], "Change 7");
    assert_eq!(latest_started_pid(&read_all(&client, &chat.id)), Some(agent), "the agent the last hub started");
}

/// The hub reads the workspace's follows with its own pull request. Returns once it has asked GitHub.
fn read_github(github: &StandInGithub, client: &Connection, workspace: &WorkspaceId) {
    let asked = github.queries();
    let _watching =
        client.follow(protocol::client::subscriptions::Subject::Workspace { id: workspace.clone() }).unwrap();
    wait_until("the hub to ask GitHub", || github.queries() > asked);
}

/// What the chat's follows told its agent, each with how many times the agent took it.
fn told(events: &[SessionEvent]) -> Vec<(String, usize)> {
    let taken = |seq| {
        events.iter().filter(move |event| matches!(event.body, EventBody::PromptTaken { prompt } if prompt == seq))
    };
    let told = events.iter().filter_map(|event| match &event.body {
        EventBody::UserPrompt { prompt, from: PromptFrom::Follow { .. }, .. } => {
            Some((prompt.text.clone(), taken(event.seq).count()))
        }
        _ => None,
    });
    told.collect()
}

/// What the call said, and the follow it started.
fn follow(client: &Connection, chat: &SessionId) -> (String, Follow) {
    let answered = calls::run(client, chat, FOLLOW, 1);
    let [(text, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let [follow] = test_hub::listed_session(client, chat).follows.try_into().unwrap();
    (text.clone(), follow)
}

/// The hub keeps what it told, so the read after the restart, which finds what the last one did, tells nothing. A hub
/// that dies leaves the agent running, so the next hub tells that one.
#[test]
fn an_agent_following_its_pull_request_through_a_failing_check_until_it_passes_hears_each_once_across_a_restart() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (mut daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (workspace, chat) = workspace_on_github(&daemon, &client);

    let (said, follow) = follow(&client, &chat.id);
    let following = test_hub::listed_session(&client, &chat.id);
    let agent = started_pid(&read_all(&client, &chat.id)).unwrap();
    github.say(7, Failed);
    read_github(&github, &client, &workspace.id);
    wait_for_turn_end(&client, &chat.id, 2);
    drop(client);
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let carried_on = test_hub::listed_session(&client, &chat.id);
    read_github(&github, &client, &workspace.id);
    github.say(7, Passed);
    read_github(&github, &client, &workspace.id);
    let events = wait_for_turn_end(&client, &chat.id, 3);

    let id = follow.id.as_str();
    let receipt = serde_json::from_str::<Value>(&said).unwrap();
    assert_eq!(receipt["follow_id"], id);
    assert_eq!(receipt["until"], "required_checks");
    assert_eq!(receipt["follow_ended"], false);
    assert_eq!((follow.told_by, following.status), (ToldBy::Queue, SessionStatus::Idle), "answered with no task");
    assert!(following.background_tasks.is_empty());
    let each_once = [
        (format!("#7's checks failed: checks (follow {id})."), 1),
        (format!("The required checks passed on #7, which ended follow {id}."), 1),
    ];
    assert_eq!(told(&events), each_once);
    let open: Vec<_> = carried_on.follows.iter().map(|open| &open.id).collect();
    assert_eq!((open, carried_on.queue_held), (vec![&follow.id], false), "nothing was cut off");
    assert_eq!(latest_started_pid(&events), Some(agent), "the agent that was running");
    assert_eq!(test_hub::listed_session(&client, &chat.id).follows, [], "and none once it has ended");
}

#[test]
fn an_agent_whose_follow_the_person_stops_is_told_so() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (_, chat) = workspace_on_github(&daemon, &client);
    let (_, follow) = follow(&client, &chat.id);

    let stopped = client.session_call_off_wait(&chat.id, &follow.id).unwrap();
    let events = wait_for_turn_end(&client, &chat.id, 2);

    assert_eq!(stopped.follows, [], "the follow is over at once");
    let id = follow.id.as_str();
    assert_eq!(told(&events), [(format!("The person stopped following #7, which ended follow {id}."), 1)]);
    wait_for_status(&client, &chat.id, SessionStatus::Idle);
}

#[test]
fn an_agent_stopping_its_follow_by_its_id_isnt_told_of_it() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (_, chat) = workspace_on_github(&daemon, &client);
    let (_, follow) = follow(&client, &chat.id);
    let id = follow.id.as_str();

    let answered = calls::run(&client, &chat.id, &format!(r#"mcp:stop_following {{"follow_id":"{id}"}}"#), 2);
    wait_for_status(&client, &chat.id, SessionStatus::Idle);

    let [(text, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let stopped = serde_json::from_str::<Value>(text).unwrap();
    assert_eq!(stopped["follow_id"], id);
    assert_eq!(stopped["follow_ended"], true);
    assert_eq!(stopped["end_reason"], "cancelled");
    assert_eq!(stopped["pull_requests"], json!([7]));
    assert_eq!(test_hub::listed_session(&client, &chat.id).follows, []);
    assert_eq!(told(&read_all(&client, &chat.id)), []);
}

/// A hub that stops, or goes with the machine, takes the agent with it, so the next hub starts it again to tell it.
fn a_follow_lasts_across_a_restart(stop: impl FnOnce(&mut TestDaemon)) {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (mut daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (workspace, chat) = workspace_on_github(&daemon, &client);
    let (_, follow) = follow(&client, &chat.id);
    let agent = started_pid(&read_all(&client, &chat.id)).unwrap();
    drop(client);

    stop(&mut daemon);
    github.say(7, Passed);
    daemon.start_hub();
    let client = daemon.client();
    let following = test_hub::listed_session(&client, &chat.id);
    read_github(&github, &client, &workspace.id);
    let events = wait_for_turn_end(&client, &chat.id, 2);

    assert_eq!((following.follows, following.queue_held), (vec![follow.clone()], false), "nothing was cut off");
    let id = follow.id.as_str();
    assert_eq!(told(&events), [(format!("The required checks passed on #7, which ended follow {id}."), 1)]);
    let told_by = latest_started_pid(&events);
    assert!(told_by.is_some_and(|told_by| told_by != agent), "the agent went with the hub, so another tells");
}

#[test]
fn a_follow_lasts_across_the_hub_going_with_its_workers() {
    a_follow_lasts_across_a_restart(TestDaemon::kill_hub_and_workers);
}

#[test]
fn a_follow_lasts_across_the_hub_stopping_and_starting_again() {
    let stop = |daemon: &mut TestDaemon| {
        daemon.client().hub_shutdown().unwrap();
        let mut hub = daemon.hub.take().unwrap();
        wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    };
    a_follow_lasts_across_a_restart(stop);
}

/// The app stops an older hub to update it only if that cuts nothing off, which a chat whose only work is a follow
/// doesn't.
#[test]
fn a_follow_lasts_across_the_hub_stopping_for_an_update() {
    let stop = |daemon: &mut TestDaemon| {
        let client = daemon.client();
        // The previous client's connection has closed, but the hub may not have seen it go yet. Wait only for that,
        // so the assertion below still catches a follow being counted as work that would keep the hub running.
        wait_until("the previous client to disconnect", || client.hub_status().unwrap().clients == 1);
        let stopped = stop_hub_if_idle(&client).unwrap();
        assert_eq!(stopped, IdleStop::Stopped, "a follow holds up no update");
        daemon.hub.take().unwrap().wait().unwrap();
    };
    a_follow_lasts_across_a_restart(stop);
}
