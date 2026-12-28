use protocol::capability::turns::{Goal, GoalStatus};
use protocol::capability::{Claimed, Report};
use protocol::client::ErrorCode;
use protocol::client::agent::GoalChange;
use protocol::event::EventBody;
use protocol::model::RunId;

use super::launching::{current_run, methods, worker};
use crate::hub::SessionGoal;
use crate::hub::tests::{claimed, flushed, hub_with_worktree};
use crate::session::{Item, Origin};

#[tokio::test]
async fn only_a_run_that_claims_goals_gets_them() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (_link, asked) = worker(&hub, None, claimed());
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.ensure_agent().await.unwrap();
    let result =
        hub.session_goal("s".into(), GoalChange::Start { objective: "Test".into(), budget_tokens: None }).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(methods(&asked), ["agent_start"]);
}

#[tokio::test]
async fn goal_changes_reach_the_agent_and_only_the_current_run_reports_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let mut claims = claimed();
    claims.turns.goals = Some(Claimed {});
    let (_link, asked) = worker(&hub, None, claims);
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.ensure_agent().await.unwrap();
    let before = hub.session_get(live.id.clone()).await.unwrap();
    let choice = protocol::client::sessions::SessionSelect {
        level_id: None,
        speed: None,
        id: live.id.clone(),
        agent: before.agent,
        model: Some(protocol::model::ModelName::named("sonnet")),
        effort: Some(protocol::capability::settings::Effort::Low),
    };
    let picked = hub.session_select(choice).await.unwrap();
    assert_ne!(picked.composer_selection(), protocol::prompt::ModelSelection::execution(&before));
    let start = GoalChange::Start { objective: " Fix build ".into(), budget_tokens: Some(20) };
    hub.session_goal(live.id.clone(), start).await.unwrap();
    let running = hub.session_get(live.id.clone()).await.unwrap();
    assert_eq!(running.model, before.model);
    assert_eq!(running.effort, before.effort);
    assert_eq!(running.account, before.account);
    assert_eq!(running.composer, picked.composer);
    let last = asked.lock().last().unwrap().clone();
    assert_eq!(last["control"], "set_goal");
    assert_eq!(last["objective"], "Fix build");
    assert_eq!(last["budget_tokens"], 20);
    let report = async |run, goal| {
        live.send_item(Item::Report { run, report: Report::Goal { goal }, seq: None, timing: None }).await;
        flushed(&live).await;
        hub.observation_value::<SessionGoal>(&live.observed_as())
    };
    let run = current_run(&live);
    let goal = Goal {
        created_at: Some(17),
        objective: "Fix build".into(),
        status: GoalStatus::Active,
        budget_tokens: Some(20),
        used_tokens: 8,
        used_seconds: Some(2),
        turns: None,
        reply: None,
        blocked_at: None,
    };
    assert_eq!(report(run, Some(goal.clone())).await, Some(Some(goal.clone())));
    let goal = Goal { status: GoalStatus::Blocked, reply: Some("reply".into()), ..goal };
    assert_eq!(report(run, Some(goal.clone())).await, Some(Some(goal.clone())));
    assert_eq!(report(RunId::new(900), None).await, Some(Some(goal.clone())));
    hub.session_goal(live.id.clone(), GoalChange::Clear { target: goal.target() }).await.unwrap();
    assert_eq!(report(run, None).await, Some(None));
    assert_eq!(methods(&asked), ["agent_start", "agent_control", "agent_control"]);
}

#[tokio::test]
async fn stop_withdraws_a_goal_that_has_not_been_handed_over() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let mut claims = claimed();
    claims.turns.goals = Some(Claimed {});
    let (_link, asked) = worker(&hub, None, claims);
    let live = hub.live_session(&"s".into()).await.unwrap();
    let gate = live.handing.lock().await;
    let change = GoalChange::Start { objective: "Build".into(), budget_tokens: None };
    let mut answer = std::pin::pin!(live.goal(change));
    super::order::pending(answer.as_mut());
    let cancel = hub.session_cancel(live.id.clone());
    tokio::pin!(cancel);
    tokio::select! {
        result=&mut cancel=>panic!("stop passed a handover in progress: {result:?}"),
        result=answer=>assert_eq!(result.unwrap_err().code,ErrorCode::Conflict),
    }
    drop(gate);
    cancel.await.unwrap();
    assert!(methods(&asked).is_empty());
}

#[tokio::test]
async fn a_restored_goal_report_waits_for_the_launch_reply_to_supply_its_claims() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let mut claims = claimed();
    claims.turns.goals = Some(Claimed {});
    let (_link, _asked) = worker(&hub, None, claims);
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.ensure_agent().await.unwrap();
    let run = current_run(&live);
    let launch = live.configuring.lock().await;
    let claims = live.state.lock().capabilities.take().unwrap();
    let report = live.take_report(run, Report::Goal { goal: None }, None, None);
    tokio::pin!(report);
    tokio::select! {
        biased;
        ()=&mut report=>panic!("discarded the report during launch"),
        ()=std::future::ready(())=>{},
    }
    live.state.lock().capabilities = Some(claims);
    drop(launch);
    report.await;
    assert_eq!(hub.observation_value::<SessionGoal>(&live.observed_as()), Some(None));
}

#[tokio::test]
async fn each_stop_keeps_its_own_answer_even_when_the_decision_is_on_another_page() {
    use protocol::capability::turns::GoalAction;

    use crate::store::Places;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let mut claims = claimed();
    claims.turns.goals = Some(Claimed {});
    let (_link, _asked) = worker(&hub, None, claims);
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.ensure_agent().await.unwrap();
    let run = current_run(&live);
    let mut stops = Vec::new();
    for (reply, used_tokens, action) in [("first", 12, GoalAction::Resumed), ("second", 47, GoalAction::Cleared)] {
        let goal = Goal {
            created_at: Some(17),
            objective: "Fix the sidebar".into(),
            status: GoalStatus::Blocked,
            used_tokens,
            budget_tokens: None,
            used_seconds: None,
            turns: None,
            reply: Some(reply.into()),
            blocked_at: None,
        };
        let target = goal.target();
        let blocked = EventBody::GoalBlocked { goal: Box::new(goal), resolution: None };
        let origin = Origin::Run { run, current: true, numbered: None, timing: None };
        let (event, _) = live.record(origin, blocked, None).await.unwrap();
        let command = if action == GoalAction::Resumed {
            GoalChange::Resume { target: target.clone() }
        } else {
            GoalChange::Clear { target: target.clone() }
        };
        hub.session_goal(live.id.clone(), command).await.unwrap();
        let open = hub.blocking(move |s| s.blocked_goal(&"s".into(), &target)).await.unwrap();
        assert!(open.is_none(), "an accepted action closes its block only once");
        stops.push((event, used_tokens, action));
    }
    for (event, tokens, action) in stops {
        let page = async |through| {
            let from = event.place;
            hub.blocking(move |store| {
                let places = Places { subagent: None, from, through };
                store.read_places(&"s".into(), places, 1, u64::MAX, false)
            })
            .await
            .unwrap()
            .0
            .remove(0)
        };
        assert_eq!(page(Some(event.seq)).await, event, "no later outcome in a read through the block");
        let EventBody::GoalBlocked { goal, resolution: Some(answer) } = page(None).await.body else {
            panic!("missing outcome");
        };
        assert_eq!((goal.used_tokens, answer.action), (tokens, action));
        assert!(answer.wait_ms.is_some());
    }
}

#[tokio::test]
async fn a_blocked_goals_card_goes_where_the_chat_says_the_agent_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let mut claims = claimed();
    claims.turns.goals = Some(Claimed {});
    let (_link, _asked) = worker(&hub, None, claims);
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.ensure_agent().await.unwrap();
    let run = current_run(&live);
    let shown = async |goal: &Goal| {
        live.take_report(run, Report::Goal { goal: Some(goal.clone()) }, None, None).await;
        hub.observation_value::<SessionGoal>(&live.observed_as()).flatten().unwrap().blocked_at
    };
    let mut goal = Goal {
        created_at: Some(17),
        objective: "Fix the sidebar".into(),
        status: GoalStatus::Blocked,
        budget_tokens: None,
        used_tokens: 12,
        used_seconds: None,
        turns: None,
        reply: None,
        blocked_at: None,
    };

    assert_eq!(shown(&goal).await, None, "before its reply");
    goal.reply = Some("m1".into());
    let blocked = EventBody::GoalBlocked { goal: Box::new(goal.clone()), resolution: None };
    let origin = Origin::Run { run, current: true, numbered: None, timing: None };
    let (event, _) = live.record(origin, blocked, None).await.unwrap();
    assert_eq!(shown(&goal).await, Some(event.place));
    goal.used_tokens = 15;
    assert_eq!(shown(&goal).await, Some(event.place), "as its usage changes");
    hub.session_goal(live.id.clone(), GoalChange::Resume { target: goal.target() }).await.unwrap();
    assert_eq!(shown(&goal).await, None, "once the person has decided");
}
