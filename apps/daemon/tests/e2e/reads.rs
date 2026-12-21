//! A second worktree has its own worker. Its agent is still waiting while the caller reads it.
use std::path::Path;
use std::time::Duration;

use client_core::Connection;
use protocol::link::Link;
use protocol::model::{AgentKind, NewWorkspaceDraftToKeep, Session, SessionId, Workspace};
use serde_json::{Value, json};

use crate::support::{TestDaemon, calls, wait_for_approval, wait_for_turn_end};

fn call(tool: &str, args: &Value) -> String {
    format!("mcp:{tool} {args}")
}

fn answers(results: Vec<(String, bool)>) -> Vec<Value> {
    results
        .into_iter()
        .map(|(text, error)| {
            assert!(!error, "{text}");
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e} in {text}"))
        })
        .collect()
}

fn another_project(daemon: &TestDaemon, client: &Connection) -> (Workspace, Session) {
    process::testing::repository_with_a_commit(&daemon.path("site"));
    let site = test_hub::add_checkout(client, &daemon.path("site"));
    let draft =
        NewWorkspaceDraftToKeep { project_id: Some(site.id), agent: Some(AgentKind::Claude), ..Default::default() };
    let made = client.new_workspace_create(&draft, client_core::new_request_id()).unwrap();
    (made.workspace, made.session)
}

#[test]
fn an_agent_can_read_and_prompt_a_waiting_chat_in_another_project() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (home, caller) = daemon.workspace(&client);
    let (other, sibling) = another_project(&daemon, &client);
    let workspace = Link::Workspace(other.id.clone()).to_string();
    let chat = Link::Session(sibling.id.clone()).to_string();
    std::fs::write(Path::new(other.path.as_deref().unwrap()).join("only-there.txt"), "new data\n").unwrap();
    client.session_prompt(&sibling.id, "say:first reply", None).unwrap();
    wait_for_turn_end(&client, &sibling.id, 1);
    client.session_prompt(&sibling.id, "say:so far;ask:Which?=Red/Blue", None).unwrap();
    let group = wait_for_approval(&client, &sibling.id);

    let script = prompt_and_read(&chat, &workspace);
    let records = answers(calls::run(&client, &caller.id, &script, 1));
    let [list, one, sent, status, log, prompts, search, diff, working, others, started] = records.as_slice() else {
        panic!("{records:?}")
    };
    assert_eq!(list["matched"], 1, "{list}");
    assert_eq!(list["workspaces"][0]["workspace"], workspace);
    assert_eq!(one["project"], Link::Project(other.project_id.clone()).to_string());
    assert_eq!(one["chats"][0]["chat"], chat);
    assert_eq!(sent["delivery"], "queued");
    assert_eq!(status["queued"][0]["from"], Link::Session(caller.id.clone()).to_string());
    assert_eq!(status["queued"][0]["text"], "Try the new API");
    assert_eq!(status["status"], "waiting");
    let wait = &status["waiting_on"][0];
    assert_eq!(wait["question_id"], group.as_str(), "{status}");
    assert_eq!(wait["questions"][0]["options"][1]["label"], "Blue");
    assert_eq!(log["turns"][0]["parts"][0]["text"], "say:first reply", "{log}");
    assert_eq!(log["turns"][1]["end"], "not_recorded");
    assert_eq!(log["turns"][1]["parts"][1]["text"], "so far");
    for i in 0..2 {
        assert_eq!(prompts["turns"][i]["parts"], json!([log["turns"][i]["parts"][0]]));
    }
    assert_eq!(diff["files"][0]["path"], "only-there.txt", "{diff}");
    assert!(diff["files"][0]["patch"].as_str().is_some_and(|p| p.contains("+new data")), "{diff}");
    assert_eq!(working["workspaces"][0]["workspace"], Link::Workspace(home.id).to_string());
    assert_eq!(others["matched"], 0);
    assert_eq!(started["matched"], 0);

    let hit = only_hit(search, &chat, &workspace);
    assert_eq!(hit["project"], one["project"]);
    let before = hit["get_transcript_before"].as_u64().unwrap();
    assert_eq!(before, prompts["turns"][0]["get_transcript_before"]);
    let context = |view| call("get_transcript", &json!({"chat":chat,"before":before,"view":view}));
    let script = [context("conversation"), context("expanded")].join(";");
    let opened = answers(calls::run(&client, &caller.id, &script, 2));
    let [exchange, expanded] = opened.as_slice() else { panic!("{opened:?}") };
    assert_eq!(exchange["turns"], json!([log["turns"][0]]));
    assert_eq!(expanded["turns"][0]["parts"][1]["kind"], "passage");
    assert_eq!(expanded["turns"][0]["parts"][1]["text"], "first reply");
}

fn prompt_and_read(chat: &str, workspace: &str) -> String {
    [
        call("list_workspaces", &json!({"status":["waiting"]})),
        call("get_workspace", &json!({"workspace":workspace})),
        call("prompt_chat", &json!({"chat":chat, "text":"Try the new API"})),
        call("get_chat", &json!({"chat":chat})),
        call("get_transcript", &json!({"chat":chat,"turns":2})),
        call("get_transcript", &json!({"chat":chat,"view":"prompts","turns":2})),
        call("search_transcript", &json!({"query":"FIRST rep","kind":"prompt","workspace":workspace})),
        call("get_workspace_diff", &json!({"workspace":workspace})),
        call("list_workspaces", &json!({"status":["working"]})),
        call("list_workspaces", &json!({"status":["idle","failed","setting_up"]})),
        call("list_workspaces", &json!({"started_by_me":true,"archived":true})),
    ]
    .join(";")
}

fn only_hit<'a>(search: &'a Value, chat: &str, workspace: &str) -> &'a Value {
    let [hit] = search["hits"].as_array().unwrap().as_slice() else { panic!("{search}") };
    assert_eq!(hit["chat"], chat);
    assert_eq!(hit["workspace"], workspace);
    assert_eq!(hit["snippet"], "say:first reply");
    hit
}

#[test]
fn an_unanswered_proposal_in_an_idle_chat_matches_both_filters_and_opens_by_link() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, author) = daemon.workspace(&client);
    let (_, caller) = another_project(&daemon, &client);
    let proposed = calls::run(&client, &author.id, super::proposals::PROPOSE, 1);
    let [(text, false)] = proposed.as_slice() else { panic!("{proposed:?}") };
    let receipt: Value = serde_json::from_str(text).unwrap();
    let proposal = &receipt["proposal"];
    let chat = Link::Session(author.id).to_string();
    let script = [
        call("list_workspaces", &json!({"status":["waiting"]})),
        call("list_workspaces", &json!({"status":["idle"]})),
        call("get_chat", &json!({"chat":chat})),
        call("get_proposal", &json!({"proposal":proposal,"revision":1})),
        call("withdraw_proposal", &json!({"proposal":proposal,"why":"Changed my mind."})),
    ]
    .join(";");
    let results = calls::run(&client, &caller.id, &script, 1);
    let records: Vec<Value> = results.iter().map(|(s, _)| serde_json::from_str(s).unwrap()).collect();
    let [waiting, idle, status, full, refused] = records.as_slice() else { panic!("{records:?}") };
    for list in [waiting, idle] {
        assert_eq!(list["matched"], 1, "{list}");
        let row = &list["workspaces"][0]["chats"][0];
        assert_eq!(row["status"], "idle");
        assert_eq!(row["pending_proposals"][0]["proposal"], *proposal);
    }
    assert_eq!(status["pending_proposals"][0]["questions"], full["questions"]);
    assert_eq!(full["status"], "waiting");
    assert_eq!(refused["code"], "not_found");
    assert!(results[4].1);
}

#[test]
fn a_patch_cut_before_a_long_line_leaves_the_next_selected_path_for_the_next_page() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, caller) = daemon.workspace(&client);
    let root = Path::new(workspace.path.as_deref().unwrap());
    std::fs::write(root.join("long.txt"), format!("short\n{}\n", "x".repeat(12_000))).unwrap();
    std::fs::write(root.join("small.txt"), "next\n").unwrap();
    let mut args = json!({
        "workspace":Link::Workspace(workspace.id).to_string(),
        "paths":["long.txt","small.txt"],
    });
    let page = |args: &Value, turn| {
        let results = calls::run(&client, &caller.id, &call("get_workspace_diff", args), turn);
        let [(text, false)] = results.as_slice() else { panic!("{results:?}") };
        serde_json::from_str::<Value>(text).unwrap()
    };

    let first = page(&args, 1);
    assert_eq!(first["files"][0]["omitted_lines"], 1, "{first}");
    assert_eq!(first["after"]["paths_read"], 1, "{first}");
    assert_eq!(first["files"].as_array().unwrap().len(), 1);
    args["after"] = first["after"].clone();

    let second = page(&args, 2);
    assert_eq!(second["files"].as_array().unwrap().len(), 1);
    assert_eq!(second["files"][0]["path"], "small.txt");
    assert!(second["files"][0]["patch"].as_str().unwrap().contains("+next"));
    assert!(second.get("after").is_none());
}

#[test]
fn an_agent_can_follow_its_own_prompt_from_the_message_to_the_reply_in_one_read() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    client.session_prompt(&chat.id, "say:First answer", None).unwrap();
    wait_for_turn_end(&client, &chat.id, 1);
    let script = [
        call("get_diagnostics", &json!({"sections":["login","run","worker","resources"]})),
        call("get_transcript", &json!({"view":"timeline"})),
    ]
    .join(";");
    let records = answers(calls::run(&client, &chat.id, &script, 2));
    let [current, timeline] = records.as_slice() else { panic!("{records:?}") };
    assert_eq!(current["worker"]["connection"], "connected", "{current}");
    assert_eq!(current["resources"]["state"], "unknown");
    assert_eq!(current["login"]["coverage"]["helper"], "not_applicable");
    assert!(current["login"]["helper"].get("calls").is_none());
    let run = current["run"]["id"].as_str().unwrap();
    assert_eq!(timeline["coverage"][run], current["login"]["coverage"]);
    let events = timeline["events"].as_array().unwrap();
    assert!(events.windows(2).all(|w| w[0]["seq"].as_u64() < w[1]["seq"].as_u64()));
    let prompt = events.iter().find(|r| r["text"] == "say:First answer").unwrap();
    assert_eq!(prompt["kind"], "user_prompt");
    assert_eq!(prompt["clock"], "hub");
    let answer = events.iter().find(|r| r["text"] == "First answer").unwrap();
    assert_eq!(answer["clock"], "worker");
    assert_eq!(answer["run"], run);
    for row in [prompt, answer] {
        assert!(row["occurred_at"].is_string() && row["at"].is_string(), "{row}");
        assert!(row.get("replayed").is_none());
    }
    for kind in ["prompt_dispatched", "prompt_taken"] {
        assert!(events.iter().any(|r| r["kind"] == kind && r["data"]["prompt_seq"] == prompt["seq"]), "{timeline}");
    }
    assert_eq!(events.iter().filter(|r| r["text"] == "First answer").count(), 1);
}

#[test]
fn the_next_hub_can_match_the_reconnected_run_to_its_recorded_start_and_reply() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    crate::carrying_on::finish_during_restart(&mut daemon, client, &chat.id);

    let script = [
        call("get_diagnostics", &json!({"sections":["worker","run"]})),
        call("get_transcript", &json!({"view":"diagnostics","kinds":["agent_started","turn_ended"]})),
    ]
    .join(";");
    let client = daemon.client();
    let records = answers(calls::run(&client, &chat.id, &script, 2));
    let [current, page] = records.as_slice() else { panic!("{records:?}") };
    assert_eq!(current["worker"]["connection"], "connected");
    let run = &current["run"];
    let id = run["id"].as_str().unwrap();
    let [start, reply] = page["events"].as_array().unwrap().as_slice() else { panic!("{page}") };
    assert_eq!(start["kind"], "agent_started");
    assert_eq!(start["seq"], run["start_seq"]);
    assert_eq!(start["run"], id);
    assert_eq!(reply["kind"], "turn_ended");
    assert_eq!(reply["run"], id);
    let pid = crate::support::started_pid(&crate::support::read_all(&client, &chat.id)).unwrap();
    let process = current_process(&client, &chat.id, 2);
    assert_eq!(process["pid"], pid);
}

// Allow two one-second collections and time for delivery on a busy runner.
const COLLECT_WITHIN: Duration = Duration::from_secs(5);

#[test]
fn the_hub_worker_and_agent_report_memory_and_cpu_before_the_first_diagnostics_read() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    client.session_prompt(&chat.id, "say:ready", None).unwrap();
    let events = wait_for_turn_end(&client, &chat.id, 1);
    let agent = crate::support::started_pid(&events).unwrap();
    let hub = daemon.hub_pid();
    let worker = daemon.worker_pid();
    let mut turn = 1;
    let mut ask = |script: &str| {
        turn += 1;
        answers(calls::run(&client, &chat.id, script, turn))
    };

    // CPU usage needs two observations of the same process. A new sample can arrive between the two tools.
    let query = call(
        "query_telemetry",
        &json!({
            "sql":"SELECT role, pid FROM process_metrics WHERE pid IN (?, ?, ?) AND resident_bytes > 0 \
                   AND cpu_user_seconds >= 0 AND cpu_system_seconds >= 0 \
                   GROUP BY role, source, run_id, cli, pid HAVING count(DISTINCT observed_ns) >= 2 ORDER BY role",
            "parameters":[agent, hub, worker]
        }),
    );
    let expected = json!([["agent", agent], ["hub", hub], ["worker", worker]]);
    waiting::thread::until_ok(COLLECT_WITHIN, || {
        let result = ask(&query);
        let [page] = result.as_slice() else { panic!("{result:?}") };
        if page["rows"] == expected { Ok(()) } else { Err(format!("expected {expected}, got {page}")) }
    });

    let script = [
        call("get_diagnostics", &json!({"sections":["hub","worker","run"]})),
        call("get_diagnostics", &json!({"workspace":Link::Workspace(workspace.id).to_string()})),
    ]
    .join(";");
    let result = ask(&script);
    let [current, workspace] = result.as_slice() else { panic!("{result:?}") };
    for reading in [current, workspace] {
        for (section, pid) in [("hub", hub), ("worker", worker)] {
            let process = &reading[section]["process"];
            assert_current_process(process, pid);
            assert!(process.get("cli").is_none());
        }
    }
    assert!(workspace.get("run").is_none());
    assert_eq!(workspace["resources"]["reason"], "not_reported");
    assert_current_process(&current["run"]["process"], agent);
    assert_eq!(current["run"]["process"]["cli"], 1);
}

fn assert_current_process(process: &Value, pid: u32) {
    assert_eq!(process["state"], "current", "{process}");
    assert_eq!(process["pid"], pid);
    assert!(process["observed_at"].is_string() && process["received_at"].is_string());
    assert_eq!(process["missed_batches"], 0);
    assert!(process["resident_bytes"].as_u64().is_some_and(|bytes| bytes > 0), "{process}");
    for field in ["cpu_percent", "cpu_user_seconds", "cpu_system_seconds"] {
        assert!(process[field].as_f64().is_some_and(|v| v >= 0.0), "{process}");
    }
}

fn current_process(client: &Connection, chat: &SessionId, mut turn: usize) -> Value {
    let script = call("get_diagnostics", &json!({"sections":["run"]}));
    let process = waiting::thread::until_ok(COLLECT_WITHIN, || {
        turn += 1;
        let result = answers(calls::run(client, chat, &script, turn));
        let [current] = result.as_slice() else { panic!("{result:?}") };
        let process = &current["run"]["process"];
        if process["state"] == "current" { Ok(process.clone()) } else { Err(current.to_string()) }
    });
    assert!(process["resident_bytes"].as_u64().is_some_and(|bytes| bytes > 0), "{process}");
    process
}
