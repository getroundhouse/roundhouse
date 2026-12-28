use protocol::capability::turns::Goal;
use protocol::capability::{Capabilities, Claimed};
use protocol::event::EventBody;
use protocol::fixtures::observed;
use protocol::model::{AgentKind, ModelName, RunCapabilities, RunId, SessionStatus};
use spec_screens::goal_chats;
use test_hub::TestHub;

use super::worlds::{working, working_with_steps, workspaces};

pub(super) fn working_on_one() -> TestHub {
    with_goal(working_with_steps(), Some(goal_chats::goal()))
}

pub(super) fn blocked() -> TestHub {
    idle_with_goal(goal_chats::blocked_goal())
}

pub(super) fn before_reply() -> TestHub {
    let (_, mut goal) = goal_chats::blocked_goal();
    goal.blocked_at = None;
    with_goal(working(), Some(goal))
}

pub(super) fn to_review() -> TestHub {
    idle_with_goal(goal_chats::goal_to_review())
}

pub(super) fn resolved() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, SessionStatus::Idle, goal_chats::resolved_goal());
    with_goal(hub, None)
}

pub(super) fn met() -> TestHub {
    idle_with_goal(goal_chats::met_goal())
}

fn idle_with_goal((events, goal): (Vec<EventBody>, Goal)) -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, SessionStatus::Idle, events);
    with_goal(hub, Some(goal))
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn with_goal(hub: TestHub, goal: Option<Goal>) -> TestHub {
    let chat = hub.last_session_id().unwrap();
    let mut claims = Capabilities::default();
    claims.turns.goals = Some(Claimed {});
    claims.output.todos = Some(Claimed {});
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Codex;
        session.model = ModelName::named("gpt-6.1-sol");
        session.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), claims));
    });
    hub.observe(observed::goal(chat, goal));
    hub
}
