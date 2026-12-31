use protocol::event::{AgentTask, EventBody, InferredCommand, TaskKind};

use super::control;
use super::running::Shared;

/// Between turns Codex can finish its last task without starting a turn to hear how it ended.
pub(super) async fn changed(shared: &Shared) {
    publish(shared).await;
    let between = {
        let state = shared.state.lock();
        state.turn.is_none() && !state.cancelling
    };
    if between {
        control::report_state(shared).await;
    }
}

/// Each list replaces the whole last one. A command's result stays on the thread that started it, even when its
/// subagent has ended and the task has moved to the chat.
pub(super) async fn publish(shared: &Shared) {
    let mut tasks = {
        let state = shared.state.lock();
        let mut tasks: Vec<_> = state.subagents.tasks().collect();
        for (parent, work) in &state.work {
            let part_of = parent.as_ref().filter(|id| state.subagents.at_work(id));
            tasks.extend(work.background.iter().map(|(id, command)| AgentTask {
                call: Some(id.clone()),
                command: Some(command.command.clone()),
                inferred_command: Some(InferredCommand {
                    elapsed_ms: u64::try_from(command.started.elapsed().as_millis()).unwrap_or(u64::MAX),
                }),
                part_of: part_of.cloned(),
                ..AgentTask::new(id.to_string(), TaskKind::Command)
            }));
        }
        tasks
    };
    tasks.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    shared.run.event(EventBody::AgentTasks { tasks, stopped: Vec::new() }, None).await;
}
