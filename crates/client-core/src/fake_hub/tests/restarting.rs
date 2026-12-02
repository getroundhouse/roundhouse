use protocol::event::{AgentTask, TaskKind};
use protocol::model::{RunCapabilities, RunId, SessionStatus};

use super::super::World;
use super::served::served;

fn running(status: SessionStatus, tasks: &[TaskKind]) -> World {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, status, Vec::new());
    let chat = world.sessions.last_mut().unwrap();
    chat.agent_capabilities = Some(RunCapabilities::new(RunId::new(3), protocol::fixtures::claude_claims()));
    chat.background_tasks = tasks.iter().map(|kind| AgentTask::new("t-1", *kind)).collect();
    world
}

/// As the hub decides it, which only a run at work and not told to stop is refused.
#[test]
fn a_restart_is_refused_only_where_it_would_stop_work_it_wasnt_told_to() {
    let restarts = |world: World, run: u64, force: bool| {
        let chat = world.sessions[0].id.clone();
        let (_hub, client) = served(world);
        client.session_restart_agent(&chat, RunId::new(run), force).map(|_| ()).map_err(|e| e.would_lose().is_some())
    };
    let working = || running(SessionStatus::Running, &[]);

    assert_eq!(restarts(working(), 3, false), Err(true), "it asks first");
    assert_eq!(restarts(working(), 3, true), Ok(()));
    assert_eq!(restarts(working(), 2, false), Ok(()), "a run that's gone, which is left alone");
    assert_eq!(restarts(running(SessionStatus::Background, &[TaskKind::Command]), 3, false), Err(true));
    assert_eq!(restarts(running(SessionStatus::Background, &[TaskKind::Wait]), 3, false), Ok(()), "only waiting");
    assert_eq!(restarts(running(SessionStatus::Idle, &[]), 3, false), Ok(()));
}
