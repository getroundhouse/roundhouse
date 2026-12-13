use protocol::capability::turns::{GoalStatus, OwnTurn};
use protocol::capability::{Control, Report};
use protocol::event::{AgentRunState, EventBody};
use serde_json::{Value, json};

use super::harness::Harness;
use super::script::{play, turn};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn goal(status: &str) -> Value {
    json!({"threadId":"thread","objective":"Fix the build","status":status,"tokenBudget":500,
        "createdAt":17,"tokensUsed":42,"timeUsedSeconds":8})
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
async fn setting_a_goal_starts_no_prompt_and_stop_pauses_it_before_interrupting() {
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","objective":"Fix the build",
            "tokenBudget":500,"status":"active"},"actions":[{"result":{"goal":goal("active")}},
            turn("thread","first","inProgress")]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","status":"paused"},
            "actions":[{"result":{"goal":goal("paused")}}]},
        {"on":"turn/interrupt","actions":[{"result":{}},turn("thread","first","interrupted")]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","tokenBudget":900},
            "actions":[{"result":{"goal":goal("paused")}}]},
        {"on":"thread/goal/set","params":{"threadId":"thread","origin":"user","status":"active"},
            "actions":[{"result":{"goal":goal("active")}}]},
        {"on":"thread/goal/clear","actions":[{"result":{"cleared":true}},
            {"method":"thread/goal/cleared","params":{"threadId":"thread"}}]}
    ]));
    let agent = h.started().await;
    let start = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: Some(500) };
    assert!(start.allowed(&agent.capabilities()));
    agent.control(&start).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::OwnTurn(OwnTurn::Goal), .. }) {}
    assert!(agent.control(&start).await.is_err());
    agent.control(&Control::Cancel).await.unwrap();
    h.request("thread/goal/set").await;
    h.request("turn/interrupt").await;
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
    while !matches!(
        h.next().await,
        AgentOutput::Event { body: EventBody::AgentState { state: AgentRunState::Idle }, .. }
    ) {}
    agent.stop().await;
}

#[tokio::test]
async fn a_queued_prompt_waits_if_codex_has_already_started_the_next_goal_turn() {
    use protocol::model::Seq;
    use protocol::prompt::Prompt;
    let mut h = Harness::new(&json!([
        {"on":"thread/goal/set","actions":[{"result":{"goal":goal("active")}},
            turn("thread","first","inProgress"),turn("thread","first","completed"),
            turn("thread","second","inProgress")]},
        {"on":"turn/steer","actions":[{"result":{"turnId":"second"}}]}
    ]));
    let agent = h.started().await;
    agent.control(&Control::SetGoal { objective: "Fix the build".into(), budget_tokens: Some(500) }).await.unwrap();
    for _ in 0..2 {
        while !matches!(h.next().await, AgentOutput::Event { body: EventBody::OwnTurn(OwnTurn::Goal), .. }) {}
    }
    let mut prompt = Prompt::new("Check docs");
    prompt.separate_turn = true;
    assert!(matches!(agent.prompt(Seq::FIRST, &prompt).await, Err(crate::AgentError::AfterTheTurn)));
    prompt.separate_turn = false;
    agent.prompt(Seq::new(2), &prompt).await.unwrap();
    assert_eq!(h.request("turn/steer").await["params"]["expectedTurnId"], "second");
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
        Start::Resume { conversation: "thread".into() },
    );
    let agent = h.started().await;
    h.request("thread/goal/set").await;
    h.request("thread/resume").await;
    let target = agent.shared.state.lock().goal.as_ref().unwrap().target();
    assert_eq!(target.status, GoalStatus::Paused);
    let start = Control::SetGoal { objective: "Replacement".into(), budget_tokens: None };
    assert!(matches!(agent.control(&start).await, Err(crate::AgentError::Refused(_))));
    while !matches!(
        h.next().await,
        AgentOutput::Event { body: EventBody::AgentState { state: AgentRunState::Idle }, .. }
    ) {}
    agent.control(&Control::ClearGoal { target }).await.unwrap();
    h.request("thread/goal/clear").await;
    agent.stop().await;
}
