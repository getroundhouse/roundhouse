use protocol::capability::Control;
use protocol::capability::approvals::{Decision, Remember};
use protocol::event::{AgentRunState, ContentBlock, EventBody};
use protocol::model::{Seq, SubagentId};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::super::handoff::script::heard;
use super::super::harness::Harness;
use super::fixtures::activity;
use crate::codex::tests::script::{bodies, command, play, terminal, turn};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

#[tokio::test]
async fn a_late_child_tool_result_is_recorded_once_with_its_subagent() {
    let result = command("child", "first", "old-command", true);
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        activity("thread", "root-turn", "child", "spawn", "started", true),
        turn("child", "first", "inProgress"),
        command("child", "first", "old-command", false),
        turn("child", "first", "completed"),
        turn("child", "second", "inProgress"),
        result.clone(),
        result,
        turn("child", "second", "completed"),
    ])
    .await;
    let events = bodies(&output);
    let results: Vec<_> = events
        .iter()
        .filter_map(|body| {
            let EventBody::AgentUser { subagent, blocks } = body else { return None };
            blocks
                .iter()
                .any(|b| matches!(b,ContentBlock::CallResult{tool_use_id,..} if tool_use_id.as_str()=="old-command"))
                .then(|| subagent.as_ref().unwrap().as_str())
        })
        .collect();
    assert_eq!(results, ["child"], "a child is one subagent however many turns it takes");
}

#[tokio::test]
async fn a_subagents_command_moves_to_the_chat_when_it_ends_and_keeps_its_result_in_the_subagent() {
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        terminal("thread", "root-turn", "build", "1"),
        activity("thread", "root-turn", "child", "spawn", "started", true),
        terminal("thread", "root-turn", "parent-check", "3"),
        turn("child", "first", "inProgress"),
        terminal("child", "first", "tests", "2"),
        terminal("child", "first", "child-check", "4"),
        command("thread", "root-turn", "parent-check", true),
        command("child", "first", "child-check", true),
        turn("thread", "root-turn", "completed"),
        turn("child", "first", "completed"),
        turn("child", "second", "inProgress"),
        command("thread", "root-turn", "build", true),
        turn("child", "second", "completed"),
        command("child", "first", "tests", true),
    ])
    .await;

    let events = bodies(&output);
    let tasks: Vec<_> = events
        .iter()
        .filter_map(|event| {
            let EventBody::AgentTasks { tasks, .. } = event else { return None };
            Some(
                tasks
                    .iter()
                    .map(|task| (task.id.as_str(), task.part_of.as_ref().map(SubagentId::as_str)))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let (build, child, tests) = (("build", None), ("spawn", None), ("tests", None));
    let in_tab = ("tests", Some("child"));
    assert_eq!(
        tasks,
        [
            vec![build, child],
            vec![build, child, in_tab],
            vec![build, tests],
            vec![build, child, in_tab],
            vec![child, in_tab],
            vec![tests],
            vec![],
        ]
    );
    assert!(events.iter().any(|event| matches!(event, EventBody::AgentUser { subagent: Some(child), blocks }
        if child.as_str() == "child" && matches!(blocks.as_slice(), [ContentBlock::CallResult { tool_use_id, .. }]
            if tool_use_id.as_str() == "tests"))));
}

fn waiting_child() -> Vec<Value> {
    vec![
        json!({"result":{"turn":{"id":"root-turn"}}}),
        turn("thread", "root-turn", "inProgress"),
        activity("thread", "root-turn", "child", "spawn", "started", true),
        turn("child", "child-turn", "inProgress"),
        command("child", "child-turn", "approved-command", false),
        json!({"id":90,"method":"item/commandExecution/requestApproval","params":{"threadId":"child","turnId":"child-turn","itemId":"approved-command"}}),
        turn("thread", "root-turn", "completed"),
        json!({"method":"test/ready","params":{}}),
    ]
}

#[tokio::test]
async fn cancelling_a_completed_root_with_only_a_child_approval_emits_no_second_outcome() {
    let mut h = Harness::new(&json!([{"on":"turn/start","actions":waiting_child()}]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Delegate")).await.unwrap();
    assert_eq!(
        heard(&mut h.rx, "test/ready").await,
        ["idle, ready", "begin working, ready", "1 accepted", "turn ended: Success", "idle, ready", "test/ready"]
    );
    agent.cancel().await.unwrap();
    agent.shared.rpc.write(&json!({"method":"test/barrier"})).await.unwrap();
    loop {
        let output = h.next().await;
        assert!(!matches!(
            output,
            AgentOutput::Event { body: EventBody::TurnEnded { .. } | EventBody::ApprovalResolved { .. }, .. }
        ));
        if matches!(output,AgentOutput::Event{body:EventBody::AgentOther{kind,..},..} if kind=="test/request") {
            break;
        }
    }
    assert_eq!(agent.shared.state.lock().waiting.len(), 1);
    agent.stop().await;
}

#[tokio::test]
async fn resolving_a_child_approval_restores_background_state_when_the_root_is_finished() {
    for native in [false, true] {
        let mut h = Harness::new(&json!([
            {"on":"turn/start","actions":waiting_child()},
            {"on":"test/resolve","actions":[{"method":"serverRequest/resolved","params":{"requestId":90}}]}
        ]));
        let agent = h.started().await;
        agent.prompt(Seq::FIRST, &Prompt::new("Delegate")).await.unwrap();
        drain_to(&mut h, "test/ready").await;
        let approval = agent.shared.state.lock().waiting.keys().next().unwrap().clone();
        if native {
            agent.shared.rpc.write(&json!({"method":"test/resolve"})).await.unwrap();
        } else {
            agent
                .control(&Control::Decide { approval, decision: Decision::Allow { remember: Remember::Once } })
                .await
                .unwrap();
        }
        // Codex withdrawing its request is recorded here. A decision is the hub's to record, before it's sent.
        let mut resolved = 0;
        loop {
            let AgentOutput::Event { body, .. } = h.next().await else { continue };
            if let EventBody::AgentState { state } = body {
                assert_eq!(state, AgentRunState::Idle);
                break;
            }
            resolved += usize::from(matches!(body, EventBody::ApprovalResolved { .. }));
        }
        assert_eq!(resolved, usize::from(native));
        assert!(agent.shared.state.lock().subagents.runs.values().any(|run| !run.ended));
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_child_ending_with_an_approval_leaves_other_children_in_background() {
    let mut actions = waiting_child();
    actions.remove(0);
    // The second child is registered while the root turn is still active.
    actions.splice(
        2..2,
        [
            activity("thread", "root-turn", "other", "other-spawn", "started", true),
            turn("other", "other-turn", "inProgress"),
        ],
    );
    actions.push(turn("child", "child-turn", "completed"));
    let output = play(actions).await;
    let events = bodies(&output);
    let last_tasks = events
        .iter()
        .rev()
        .find_map(|body| if let EventBody::AgentTasks { tasks, .. } = body { Some(tasks) } else { None })
        .unwrap();
    assert_eq!(last_tasks.len(), 1);
    assert_eq!(last_tasks[0].call.as_ref().unwrap().as_str(), "other-spawn");
    assert!(matches!(events.last(), Some(EventBody::AgentState { state: AgentRunState::Idle })));
}

async fn drain_to(h: &mut Harness, marker: &str) {
    loop {
        if matches!(h.next().await,AgentOutput::Event{body:EventBody::AgentOther{kind,..},..} if kind==marker) {
            return;
        }
    }
}
