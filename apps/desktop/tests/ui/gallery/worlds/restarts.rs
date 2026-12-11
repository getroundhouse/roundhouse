#![cfg(test)]

use protocol::event::{AgentTask, TaskKind};
use protocol::model::{AgentKind, SessionId, SessionStatus};
use test_hub::TestHub;

use super::chat_servers::running;
use super::scenarios::unread;

/// The screen's other chat, the seventh made, whose tab the screens open the menu of.
const OTHER_CHAT: &str = "chat-7";

/// Its Claude agent is idle, and it has a reply nobody has read.
pub(in super::super) fn agent_running() -> TestHub {
    with_the_agent(SessionStatus::Idle, &[])
}

pub(in super::super) fn agent_working() -> TestHub {
    with_the_agent(SessionStatus::Running, &[])
}

/// Its turn is over, with two commands still running in the background.
pub(in super::super) fn agent_in_the_background() -> TestHub {
    with_the_agent(SessionStatus::Background, &[TaskKind::Command, TaskKind::Monitor])
}

fn with_the_agent(status: SessionStatus, tasks: &[TaskKind]) -> TestHub {
    let hub = unread();
    let id = SessionId::from(OTHER_CHAT);
    let tasks = tasks.iter().enumerate().map(|(at, kind)| AgentTask::new(format!("task-{at}"), *kind)).collect();
    hub.update_session(&id, |chat| {
        chat.status = status;
        chat.agent_capabilities = running(AgentKind::Claude);
        chat.background_tasks = tasks;
    });
    hub
}
