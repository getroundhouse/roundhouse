//! When each run is given a set is tested in `crate::session::had_servers`. On tokio's paused clock, so that nothing
//! more is asked is known once the clock moves.

use protocol::capability::setup::{ServerState, Taken, ToolServerChanges};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{AgentRunState, AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::model::RunId;
use tokio::sync::oneshot;

use super::edited::given;
use super::reconnecting::settled;
use super::reloading::{Running, claims_reloading};
use crate::hub::tests::{store_of, tool_servers_of};
use crate::session::queue::tests::ended;
use crate::session::{Item, LiveSession};
use crate::tool_servers::tests::{add_to_project, with_key};

async fn taking(taken: Taken) -> Running {
    let mut claims = claims_reloading();
    claims.setup.tool_server_changes = Some(ToolServerChanges { taken });
    given(claims, ServerState::Connected).await
}

async fn event(live: &LiveSession, run: RunId, body: EventBody) {
    let body = Box::new(body);
    live.send_item(Item::Event { run, body, raw: None, attachments: Vec::new(), seq: None, timing: None }).await;
    settled(live).await;
}

impl Running {
    async fn added(&self) {
        tool_servers_of(&self.hub).add(with_key("u", "Sentry", "made-up")).unwrap();
        settled(&self.live).await;
    }

    /// Adds the server `v` to the project `r2`, where the run's workspace is of the project `r`.
    async fn added_elsewhere(&self) {
        store_of(&self.hub).add_project(&"r2".into(), &"repo-r2".into(), "second", "/second", 0).unwrap();
        add_to_project(tool_servers_of(&self.hub), "r2", with_key("v", "Zulip", "made-up")).unwrap();
        settled(&self.live).await;
    }

    /// Adds the server `w` to the run's project.
    async fn added_to_its_project(&self) {
        add_to_project(tool_servers_of(&self.hub), "r", with_key("w", "Notion", "made-up")).unwrap();
        settled(&self.live).await;
    }

    async fn removed(&self) {
        tool_servers_of(&self.hub).remove(&"t".into()).unwrap();
        settled(&self.live).await;
    }

    async fn tasks(&self, running: usize) {
        let tasks = (0..running).map(|i| AgentTask::new(format!("c{i}"), TaskKind::Command)).collect();
        event(&self.live, self.run, EventBody::AgentTasks { tasks, stopped: Vec::new() }).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_claude_run_is_given_a_server_added_to_its_project_or_removed_mid_turn_at_once() {
    let claude = taking(Taken::AtOnce).await;
    claude.turn(AgentRunState::Running).await;

    claude.added().await;
    claude.added_elsewhere().await;
    claude.added_to_its_project().await;
    claude.removed().await;

    assert_eq!(claude.told(), ["give t u", "give t u w", "give u w"], "and nothing of another project's");
}

#[tokio::test(start_paused = true)]
async fn a_codex_run_is_given_a_server_added_once_its_turn_has_ended_and_nothing_runs_in_the_background() {
    let codex = taking(Taken::WhenIdle).await;
    codex.turn(AgentRunState::Running).await;
    codex.tasks(1).await;

    codex.added().await;
    event(&codex.live, codex.run, ended(TurnOutcome::Success)).await;
    assert_eq!(codex.told(), Vec::<String>::new(), "a command still runs");

    codex.tasks(0).await;
    assert_eq!(codex.told(), ["give t u"]);
}

/// Its worker answered, so the agent was asked, and isn't asked again until the hub's servers change.
#[tokio::test(start_paused = true)]
async fn a_set_the_agent_refused_isnt_given_again() {
    let claude = taking(Taken::AtOnce).await;
    let (answer, held) = oneshot::channel();
    answer.send(Err(ApiError::new(ErrorCode::Worker, "the agent refused"))).unwrap();
    *claude.worker.next_control.lock() = Some(held);

    claude.added().await;
    claude.turn(AgentRunState::Running).await;
    claude.turn(AgentRunState::Idle).await;

    assert_eq!(claude.told(), ["give t u"]);
}
