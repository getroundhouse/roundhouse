use protocol::capability::turns::{GoalStatus, OwnTurn};
use protocol::capability::{Control, Report};
use protocol::event::EventBody;
use serde_json::{Value, json};

use super::handoff::script::heard;
use super::harness::Harness;
use super::script::{bodies, item, message, play, turn};
use crate::{AgentOutput, AgentProcess};

fn goal(status: &str) -> Value {
    json!({"threadId":"thread","objective":"Fix the build","status":status,"tokenBudget":500,
        "createdAt":17,"tokensUsed":42,"timeUsedSeconds":8})
}

fn goal_replies(output: &[AgentOutput]) -> impl DoubleEndedIterator<Item = Option<&str>> {
    output.iter().filter_map(|item| {
        let AgentOutput::Report(Report::Goal { goal: Some(goal) }) = item else { return None };
        Some(goal.reply.as_ref().map(protocol::model::MessageId::as_str))
    })
}

#[tokio::test]
async fn only_the_reply_in_the_turn_that_blocked_the_goal_travels_with_it() {
    for (status, turn_id, outcome, expected) in [
        ("blocked", "root-turn", "completed", Some("message-thread-root-turn")),
        ("complete", "root-turn", "completed", None),
        ("blocked", "elsewhere", "completed", None),
        ("blocked", "root-turn", "interrupted", None),
        ("paused", "root-turn", "completed", None),
    ] {
        let update = |turn: Option<&str>| {
            json!({"method":"thread/goal/updated",
            "params":{"threadId":"thread","turnId":turn,"goal":goal(status)}})
        };
        let output = play(vec![
            turn("thread", "root-turn", "inProgress"),
            update(Some(turn_id)),
            item(
                "thread",
                "root-turn",
                json!({"type":"agentMessage","id":"progress","phase":"commentary","text":"Checking"}),
                true,
            ),
            message("thread", "root-turn", "My reply"),
            turn("thread", "root-turn", outcome),
            update(None),
            turn("thread", "next", "inProgress"),
            message("thread", "next", "An unrelated reply"),
            turn("thread", "next", "completed"),
        ])
        .await;

        assert_eq!(goal_replies(&output).next_back(), Some(expected), "{status} {turn_id} {outcome}");
        let events = bodies(&output);
        let stops: Vec<_> = events
            .iter()
            .enumerate()
            .filter_map(|(i, body)| {
                let EventBody::GoalBlocked { goal, resolution: None } = body else { return None };
                assert!(matches!(events[i + 1], EventBody::TurnEnded { .. }));
                Some(goal.reply.as_ref().unwrap().as_str())
            })
            .collect();
        assert_eq!(stops, expected.into_iter().collect::<Vec<_>>());
    }
}

#[tokio::test]
async fn a_completion_follows_the_reply_once_with_the_last_usage() {
    let mut last = goal("complete");
    last["tokensUsed"] = json!(99);
    let update = |turn: Option<&str>, goal: Value| json!({"method":"thread/goal/updated","params":{"threadId":"thread","turnId":turn,"goal":goal}});
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        update(Some("root-turn"), goal("complete")),
        message("thread", "root-turn", "The build passed."),
        update(None, last),
        turn("thread", "root-turn", "completed"),
        update(None, goal("complete")),
    ])
    .await;

    let events = bodies(&output);
    let summaries = events.iter().filter(|event| matches!(event, EventBody::GoalMet(_))).count();
    assert_eq!(summaries, 1);
    let at = events.iter().position(|event| matches!(event, EventBody::GoalMet(_))).unwrap();
    assert!(matches!(events[at - 1], EventBody::Assistant { .. }));
    assert!(matches!(events[at + 1], EventBody::TurnEnded { .. }));
    let EventBody::GoalMet(met) = events[at] else { unreachable!() };
    assert_eq!(met.objective, "Fix the build");
    assert_eq!((met.used_tokens, met.used_seconds, met.budget_tokens), (99, Some(8), Some(500)));
}

#[tokio::test]
async fn reopening_a_completed_goal_records_nothing_and_the_next_goal_starts_fresh() {
    use protocol::capability::conversation::Start;
    let mut h = Harness::starting(
        &json!([
            {"on":"thread/goal/get","actions":[{"result":{"goal":goal("complete")}}]},
            {"on":"thread/resume","actions":[{"result":{"thread":{"id":"thread"}}},
                {"method":"thread/goal/updated","params":{"threadId":"thread","goal":goal("complete")}}]},
            {"on":"thread/goal/clear","params":{"threadId":"thread"},"actions":[{"result":{"cleared":true}},
                {"method":"thread/goal/cleared","params":{"threadId":"thread"}}]},
            {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","objective":"Fix the build",
                "tokenBudget":null,"status":"active"},"actions":[{"result":{"goal":goal("active")}}]}
        ]),
        crate::AgentOptions::default(),
        Start::Resume { conversation: "thread".into(), history: Vec::new() },
    );
    let agent = h.started().await;
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: None };
    agent.control(&start).await.unwrap();
    let mut cleared = false;
    loop {
        let item = h.next().await;
        assert!(!matches!(item, AgentOutput::Event { body: EventBody::GoalMet(_), .. }));
        if let AgentOutput::Report(Report::Goal { goal }) = item {
            if goal.is_none() {
                cleared = true;
            } else if goal.is_some_and(|g| g.status == GoalStatus::Active) {
                break;
            }
        }
    }
    assert!(cleared);
    assert!(agent.control(&start).await.is_err());
    agent.stop().await;
}

#[tokio::test]
async fn an_unchanged_block_does_not_confirm_a_resume_or_clear() {
    use protocol::capability::conversation::Start;
    let mut h = Harness::starting(
        &json!([
            {"on":"thread/goal/get","actions":[{"result":{"goal":goal("blocked")}}]},
            {"on":"thread/resume","actions":[{"result":{"thread":{"id":"thread"}}},
                {"method":"thread/goal/updated","params":{"threadId":"thread","goal":goal("blocked")}}]},
            {"on":"thread/goal/set","actions":[{"result":{"goal":goal("blocked")}}]},
            {"on":"thread/goal/clear","actions":[{"result":{"cleared":false}}]}
        ]),
        crate::AgentOptions::default(),
        Start::Resume { conversation: "thread".into(), history: Vec::new() },
    );
    let agent = h.started().await;
    let target = agent.shared.state.lock().goal.as_ref().unwrap().target();
    for control in [Control::ResumeGoal { target: target.clone() }, Control::ClearGoal { target }] {
        assert!(matches!(agent.control(&control).await, Err(crate::AgentError::Refused(_))));
    }
    agent.stop().await;
}

#[tokio::test]
async fn commentary_alone_is_never_the_reply_for_a_blocked_goal() {
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        json!({"method":"thread/goal/updated",
            "params":{"threadId":"thread","turnId":"root-turn","goal":goal("blocked")}}),
        item(
            "thread",
            "root-turn",
            json!({
                "type":"agentMessage","id":"progress","phase":"commentary","text":"Checking"
            }),
            true,
        ),
        turn("thread", "root-turn", "completed"),
    ])
    .await;
    assert_eq!(goal_replies(&output).collect::<Vec<_>>(), [None]);
}

#[tokio::test]
async fn a_goal_codex_sets_has_its_own_usage_and_ends_independently_of_the_turn() {
    let update = |goal: Value| json!({"method":"thread/goal/updated","params":{"threadId":"thread","goal":goal}});
    let mut other = goal("active");
    other["threadId"] = json!("another");
    let mut actions = vec![turn("thread", "root-turn", "inProgress"), update(other)];
    for status in ["active", "paused", "blocked", "usageLimited", "budgetLimited", "complete", "future"] {
        actions.push(update(goal(status)));
    }
    actions.push(json!({"method":"thread/goal/cleared","params":{"threadId":"thread"}}));
    actions.push(turn("thread", "root-turn", "completed"));
    let output = play(actions).await;
    let mut statuses = Vec::new();
    for item in output {
        if let AgentOutput::Report(Report::Goal { goal }) = item {
            statuses.push(goal.map(|goal| {
                assert_eq!(
                    (goal.budget_tokens, goal.used_tokens, goal.used_seconds, goal.turns),
                    (Some(500), 42, Some(8), None)
                );
                goal.status
            }));
        }
    }
    assert_eq!(
        statuses,
        [
            Some(GoalStatus::Active),
            Some(GoalStatus::Paused),
            Some(GoalStatus::Blocked),
            Some(GoalStatus::Limited),
            Some(GoalStatus::OverBudget),
            Some(GoalStatus::Met),
            Some(GoalStatus::Unknown),
            None
        ]
    );
}

#[tokio::test]
async fn setting_a_goal_starts_no_prompt_and_stop_pauses_it_then_interrupts_and_ends_codex() {
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","objective":"Fix the build",
            "tokenBudget":500,"status":"active"},"actions":[{"result":{"goal":goal("active")}},
            turn("thread","first","inProgress")]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","status":"paused"},
            "actions":[{"result":{"goal":goal("paused")}}]},
        {"on":"turn/interrupt","actions":[{"result":{}},turn("thread","first","interrupted")]}
    ]));
    let agent = h.started().await;
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: Some(500) };
    assert!(start.allowed(&agent.capabilities()));
    agent.control(&start).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::OwnTurn(OwnTurn::Goal), .. }) {}
    assert!(agent.control(&start).await.is_err());

    let cancelled = agent.control(&Control::Cancel).await;

    assert!(matches!(cancelled, Err(crate::AgentError::Exited)), "{cancelled:?}");
    assert!(agent.is_gone());
    h.request("thread/goal/set").await;
    h.request("turn/interrupt").await;
}

#[tokio::test]
async fn a_goals_budget_and_state_change_only_for_the_goal_that_was_shown() {
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","objective":"Fix the build",
            "tokenBudget":500,"status":"active"},"actions":[{"result":{"goal":goal("paused")}}]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","tokenBudget":900},
            "actions":[{"result":{"goal":goal("paused")}}]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","status":"active"},
            "actions":[{"result":{"goal":goal("active")}}]},
        {"on":"thread/goal/clear","actions":[{"result":{"cleared":true}},
            {"method":"thread/goal/cleared","params":{"threadId":"thread"}}]}
    ]));
    let agent = h.started().await;
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: Some(500) };
    agent.control(&start).await.unwrap();
    let current = || agent.shared.state.lock().goal.as_ref().unwrap().target();
    let mut old = current();
    old.created_at = Some(9);
    assert!(agent.control(&Control::ClearGoal { target: old }).await.is_err());
    agent.control(&Control::SetGoalBudget { target: current(), budget_tokens: Some(900) }).await.unwrap();
    agent.control(&Control::ResumeGoal { target: current() }).await.unwrap();
    agent.control(&Control::ClearGoal { target: current() }).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Report(Report::Goal { goal: None })) {}
    agent.stop().await;
}

#[tokio::test]
async fn a_refused_first_goal_leaves_the_chat_idle() {
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","actions":[{"error":{"code":-32600,"message":"goals disabled"}}]}
    ]));
    let agent = h.started().await;
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: None };
    assert!(agent.control(&start).await.is_err());
    opened_without_a_turn(&mut h);
    agent.stop().await;
}

fn opened_without_a_turn(h: &mut Harness) {
    let mut opened = false;
    while let Ok(output) = h.rx.try_recv() {
        if let AgentOutput::Event { body, .. } = output {
            if let EventBody::AgentInit { launch_only, .. } = body {
                assert!(launch_only);
                opened = true;
            }
            assert!(!matches!(body, EventBody::AgentState { .. } | EventBody::TurnEnded { .. }), "{body:?}");
        }
    }
    assert!(opened);
}

#[tokio::test]
async fn each_turn_codex_starts_for_its_goal_is_reported_as_a_goal_turn() {
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","actions":[{"result":{"goal":goal("active")}},
            turn("thread","first","inProgress"),turn("thread","first","completed"),
            turn("thread","second","inProgress")]}
    ]));
    let agent = h.started().await;
    agent.control(&Control::SetGoal { objective: "Fix the build".into(), budget_tokens: Some(500) }).await.unwrap();
    for expected in [
        ["idle, ready", "goal Active", "begin working, ready"],
        ["turn ended: Success", "idle, ready", "begin working, ready"],
    ] {
        assert_eq!(heard(&mut h.rx, "begin working, ready").await, expected);
        assert!(matches!(h.next().await, AgentOutput::Event { body: EventBody::OwnTurn(OwnTurn::Goal), .. }));
    }
    agent.stop().await;
}

#[tokio::test]
async fn the_thread_gets_live_settings_before_a_goal_can_start_or_resume() {
    use protocol::capability::settings::{Effort, Settings};

    use crate::codex::claims::{full_access, plan};
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","at":1,"actions":[{"result":{"goal":goal("active")}},turn("thread","one","inProgress")]},
        {"on":"thread/goal/set","at":2,"actions":[{"result":{"goal":goal("paused")}},turn("thread","one","completed")]},
        {"on":"thread/goal/set","at":3,"actions":[{"result":{"goal":goal("active")}}]}
    ]));
    let agent = h.started().await;
    let mode = |mode| Control::Change(Settings { mode: Some(mode), ..Settings::default() });
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: None };
    agent.control(&mode(plan())).await.unwrap();
    let plan_request = h.request("thread/settings/update").await;
    assert_eq!(plan_request["params"]["sandboxPolicy"]["type"], "readOnly");
    assert_eq!(plan_request["params"]["collaborationMode"]["mode"], "plan");
    assert!(matches!(agent.control(&start).await, Err(crate::AgentError::Refused(_))));
    agent.control(&mode(full_access())).await.unwrap();
    agent.control(&start).await.unwrap();
    h.request("thread/goal/set").await;
    agent.control(&Control::Change(Settings { effort: Some(Effort::High), ..Default::default() })).await.unwrap();
    let request = h.request("thread/settings/update").await;
    assert_eq!(request["params"]["effort"], "high");
    agent.control(&mode(plan())).await.unwrap();
    let paused = h.request("thread/goal/set").await;
    assert_eq!(paused["params"]["status"], "paused");
    let target = agent.shared.state.lock().goal.as_ref().unwrap().target();
    let resume = Control::ResumeGoal { target };
    assert!(matches!(agent.control(&resume).await, Err(crate::AgentError::Refused(_))));
    agent.control(&mode(full_access())).await.unwrap();
    agent.control(&resume).await.unwrap();
    agent.stop().await;
}

#[tokio::test]
async fn a_cold_launch_pauses_an_interrupted_goal_before_loading_its_thread() {
    use protocol::capability::conversation::Start;
    let mut h = Harness::starting(
        &json!([
            {"on":"thread/goal/get","actions":[{"result":{"goal":goal("active")}}]},
            {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","status":"paused"},
                "actions":[{"result":{"goal":goal("paused")}}]},
            {"on":"thread/resume","actions":[{"result":{"thread":{"id":"thread"}}}]},
            {"on":"thread/goal/clear","actions":[{"result":{"cleared":true}},
                {"method":"thread/goal/cleared","params":{"threadId":"thread"}}]}
        ]),
        crate::AgentOptions::default(),
        Start::Resume { conversation: "thread".into(), history: Vec::new() },
    );
    let agent = h.started().await;
    h.request("thread/goal/set").await;
    h.request("thread/resume").await;
    let target = agent.shared.state.lock().goal.as_ref().unwrap().target();
    assert_eq!(target.status, GoalStatus::Paused);
    let start = Control::SetGoal { objective: "Replacement".into(), budget_tokens: None };
    assert!(matches!(agent.control(&start).await, Err(crate::AgentError::Refused(_))));
    opened_without_a_turn(&mut h);
    agent.control(&Control::ClearGoal { target }).await.unwrap();
    h.request("thread/goal/clear").await;
    agent.stop().await;
}

#[tokio::test]
async fn a_saved_goal_that_wont_pause_keeps_the_conversation_closed() {
    use protocol::capability::conversation::Start;
    let active = json!({"result":{"goal":goal("active")}});
    let h = Harness::starting(
        &json!([
            {"on":"thread/goal/get","actions":[active]},
            {"on":"thread/goal/set","actions":[active]},
        ]),
        crate::AgentOptions::default(),
        Start::Resume { conversation: "thread".into(), history: Vec::new() },
    );
    let result = waiting::task::for_signal("Codex to refuse the launch", h.launch).await.unwrap();
    assert!(matches!(result, Err(crate::AgentError::Refused(reason)) if reason.contains("pause")));
    let calls = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(!calls.contains("thread/resume"));
}
