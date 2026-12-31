use protocol::capability::Control;
use protocol::capability::approvals::{Decision, Remember};
use protocol::capability::background::Hears;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended};
use protocol::event::{AgentRunState, AgentTask, ContentBlock, EventBody, InferredCommand, TaskKind, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::Harness;
use super::script::{bodies, command, item, play, terminal, turn};
use crate::codex::claims::claims;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn failure(turn: &str, call: &str) -> Value {
    let mut failed = command("thread", turn, call, true);
    let result = &mut failed["params"]["item"];
    result["status"] = json!("failed");
    result["aggregatedOutput"] = json!("first line\nlast line\n");
    result["exitCode"] = json!(7);
    result["durationMs"] = json!(1200);
    failed
}

#[tokio::test]
async fn overlapping_commands_stay_listed_across_turns_and_each_result_closes_just_its_call_once() {
    let failed = failure("root-turn", "tests");
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        terminal("thread", "root-turn", "quick", "1"),
        item("thread", "root-turn", json!({"type":"userMessage"}), false),
        json!({"method":"item/commandExecution/terminalInteraction","params":{"threadId":"thread","stdin":""}}),
        command("thread", "root-turn", "quick", true),
        terminal("thread", "root-turn", "tests", "2"),
        terminal("thread", "root-turn", "build", "3"),
        turn("thread", "root-turn", "completed"),
        turn("thread", "next", "inProgress"),
        failed.clone(),
        failed,
        turn("thread", "next", "completed"),
        command("thread", "root-turn", "build", true),
    ])
    .await;

    let events = bodies(&output);
    check_tasks(&events);
    let results: Vec<_> = events
        .iter()
        .filter_map(|event| result_of(event))
        .map(|(name, failed, data)| (name, failed, data.exit_code, data.output.as_str(), data.took_ms))
        .collect();
    assert_eq!(
        results,
        [
            ("quick", false, Some(0), "hello", None),
            ("tests", true, Some(7), "first line\nlast line\n", Some(1200)),
            ("build", false, Some(0), "hello", None),
        ]
    );
    assert_eq!(claims().background.background_commands.unwrap().hears, Hears::WhenItLooks);
}

fn check_commands(listed: &[AgentTask], calls: &[&str]) {
    assert_eq!(listed.len(), calls.len());
    for (task, &call) in listed.iter().zip(calls) {
        let command = AgentTask {
            command: Some("echo hello".into()),
            inferred_command: Some(task.inferred_command.unwrap()),
            call: Some(call.into()),
            ..AgentTask::new(call, TaskKind::Command)
        };
        assert_eq!(task, &command);
    }
}

#[tokio::test(start_paused = true)]
async fn each_list_counts_from_the_commands_own_start_even_after_the_turn_ends() {
    use std::time::Duration;

    use super::handoff::partly_taken::open;
    use super::handoff::script::heard;
    use super::stalled_cancel::checkpoint;

    let (codex, mut output) = open(true).await;
    codex.say(turn("thread", "one", "inProgress")).await;
    codex.say(terminal("thread", "one", "build", "1")).await;
    codex.say(checkpoint()).await;
    heard(&mut output, "test/said").await;

    for (after_ms, action, ages) in [
        (500, terminal("thread", "one", "tests", "2"), vec![500]),
        (300, turn("thread", "one", "completed"), vec![800, 300]),
        (100, command("thread", "one", "tests", true), vec![900]),
    ] {
        tokio::time::advance(Duration::from_millis(after_ms)).await;
        codex.say(action).await;
        loop {
            let next = waiting::task::for_signal("a new task list", output.recv()).await.unwrap();
            if let AgentOutput::Event { body: EventBody::AgentTasks { tasks, .. }, .. } = next {
                let commands: Vec<_> = tasks.iter().map(|task| task.inferred_command.unwrap()).collect();
                let expected: Vec<_> = ages.into_iter().map(|elapsed_ms| InferredCommand { elapsed_ms }).collect();
                assert_eq!(commands, expected);
                break;
            }
        }
    }
}

fn task_lists<'a>(events: &[&'a EventBody]) -> Vec<(usize, &'a [AgentTask])> {
    events
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(index, event)| {
            let EventBody::AgentTasks { tasks, .. } = event else { return None };
            Some((index, tasks.as_slice()))
        })
        .collect()
}

fn check_tasks(events: &[&EventBody]) {
    let lists = task_lists(events);
    let ends: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            let EventBody::TurnEnded { outcome: TurnOutcome::Success, .. } = event else { return None };
            Some(index)
        })
        .collect();
    assert_eq!(lists.len(), 4, "{events:?}");
    assert_eq!(ends.len(), 2);
    check_commands(lists[0].1, &["tests"]);
    assert!(lists[1].0 < ends[0], "the turn ends with its tasks known");
    check_commands(lists[1].1, &["build", "tests"]);
    check_commands(lists[2].1, &["build"]);
    assert!(lists[2].0 < ends[1] && ends[1] < lists[3].0);
    assert!(lists[3].1.is_empty());
    assert!(matches!(events.last(), Some(EventBody::AgentState { state: AgentRunState::Idle })));
    assert!(!events.iter().any(|e| matches!(e, EventBody::ToolCallDropped { .. })));
}

#[tokio::test]
async fn a_command_appears_when_codex_moves_on_and_leaves_as_soon_as_it_finishes() {
    let reasoning = json!({"type":"reasoning","id":"thinking"});
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        terminal("thread", "root-turn", "build", "1"),
        item("thread", "root-turn", reasoning.clone(), false),
        item("thread", "root-turn", reasoning, true),
        terminal("thread", "root-turn", "quick", "2"),
        command("thread", "root-turn", "quick", true),
        command("thread", "root-turn", "build", true),
        turn("thread", "root-turn", "completed"),
    ])
    .await;

    let events = bodies(&output);
    let lists = task_lists(&events);
    let thought = events
        .iter()
        .position(|event| {
            matches!(event, EventBody::Assistant { blocks, .. }
        if matches!(blocks.as_slice(), [ContentBlock::Thinking { .. }]))
        })
        .unwrap();
    let result = events.iter().position(|event| matches!(result_of(event), Some(("build", ..)))).unwrap();
    let end = events.iter().position(|event| matches!(event, EventBody::TurnEnded { .. })).unwrap();
    assert_eq!(lists.len(), 2);
    check_commands(lists[0].1, &["build"]);
    assert!(lists[0].0 < thought);
    assert!(lists[1].1.is_empty());
    assert!(result < lists[1].0 && lists[1].0 < end);
}

fn result_of(event: &EventBody) -> Option<(&str, bool, &CommandOutput)> {
    let EventBody::AgentUser { subagent: None, blocks } = event else { return None };
    let [ContentBlock::CallResult { tool_use_id, output: CallOutput::Command(data), is_error, .. }] = blocks.as_slice()
    else {
        return None;
    };
    Some((tool_use_id.as_str(), *is_error, data))
}

fn request(call: &str) -> Value {
    json!({"id":90,"method":"item/commandExecution/requestApproval",
        "params":{"threadId":"thread","turnId":"next","itemId":call}})
}

async fn allow(h: &mut Harness, agent: &dyn AgentProcess) {
    loop {
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, .. }, .. } = h.next().await {
            let decision = Decision::Allow { remember: Remember::Once };
            agent.control(&Control::Decide { approval: approval_id, decision }).await.unwrap();
            return;
        }
    }
}

#[tokio::test]
async fn a_command_that_started_without_a_process_id_can_outlive_the_turn_only_once_approved() {
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":[
            {"result":{"turn":{"id":"next"}}},turn("thread","next","inProgress"),
            item("thread","next",json!({"type":"userMessage"}),true),
            command("thread","next","approved",false),request("approved")
        ]},
        {"on":"","actions":[
            command("thread","next","pending",false),request("pending"),
            turn("thread","next","interrupted"),command("thread","next","approved",true),
            {"method":"test/ready","params":{}}
        ]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Run tests")).await.unwrap();

    allow(&mut h, agent.as_ref()).await;

    let mut lists = Vec::new();
    let mut results = Vec::new();
    loop {
        let AgentOutput::Event { body, .. } = h.next().await else { continue };
        if matches!(&body, EventBody::AgentOther { kind, .. } if kind == "test/ready") {
            break;
        }
        if let Some((call, ..)) = result_of(&body) {
            results.push(call.to_owned());
        }
        if let EventBody::AgentTasks { tasks, .. } = body {
            lists.push(tasks.into_iter().map(|task| task.id.to_string()).collect::<Vec<_>>());
        }
    }
    assert_eq!(lists, [vec!["approved"], vec![]]);
    assert_eq!(results, ["approved"]);
    agent.stop().await;
}

#[tokio::test]
async fn cancelling_a_later_turn_leaves_the_earlier_turns_command_to_exit_by_itself() {
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":[
            {"result":{"turn":{"id":"first"}}},turn("thread","first","inProgress"),
            item("thread","first",json!({"type":"userMessage"}),true),
            terminal("thread","first","earlier","1"),turn("thread","first","completed"),
            turn("thread","next","inProgress"),terminal("thread","next","finishing","4"),
            terminal("thread","next","current","2"),
            command("thread","next","approved",false),request("approved")
        ]},
        {"on":"turn/interrupt","actions":[{"result":{}},failure("first","earlier"),
            failure("next","finishing"),turn("thread","next","interrupted")]},
        {"on":"thread/backgroundTerminals/terminate","actions":[{"result":{"terminated":true}}]},
        {"on":"thread/backgroundTerminals/list","at":1,"actions":[{"result":{"data":[
            {"itemId":"earlier","processId":"1"},{"itemId":"current","processId":"2"}],"nextCursor":"more"}}]},
        {"on":"thread/backgroundTerminals/list","params":{"threadId":"thread","cursor":"more"},
            "actions":[{"result":{"data":[{"itemId":"approved","processId":"3"}],"nextCursor":null}}]},
        {"on":"thread/backgroundTerminals/list","actions":[{"result":{"data":[],"nextCursor":null}}]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Run tests")).await.unwrap();
    allow(&mut h, agent.as_ref()).await;

    agent.cancel().await.unwrap();

    let mut stopped = Vec::new();
    let mut results = Vec::new();
    let mut lists = Vec::new();
    loop {
        let AgentOutput::Event { body, raw, .. } = h.next().await else { continue };
        if matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. }) {
            break;
        }
        if let Some((call, _, data)) = result_of(&body) {
            results.push((call.to_owned(), data.ended.clone()));
        }
        if let EventBody::AgentTasks { tasks, .. } = &body {
            lists.push(tasks.iter().map(|task| task.id.to_string()).collect::<Vec<_>>());
        }
        if matches!(&body, EventBody::AgentOther { kind, .. } if kind == "test/request") {
            let request: serde_json::Value = serde_json::from_str(&raw.unwrap()).unwrap();
            if request["params"]["method"] == "thread/backgroundTerminals/terminate" {
                stopped.push(request["params"]["params"]["processId"].clone());
            }
        }
    }
    assert_eq!(stopped, [json!("2"), json!("3")]);
    assert_eq!(results, [("earlier".into(), Ended::Exited), ("finishing".into(), Ended::Stopped)]);
    assert_eq!(lists, [vec!["current", "finishing"], vec!["current"], vec![]]);
    agent.stop().await;
}
