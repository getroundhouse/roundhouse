#![cfg(test)]

use client_core::fake_hub::World;
use protocol::event::{AgentTask, TaskKind};
use protocol::model::{AgentKind, SessionId, SessionStatus};

use super::chat_servers::running;
use super::scenarios::unread;

/// The screen's other chat, the seventh made, whose tab the screens open the menu of.
const OTHER_CHAT: &str = "chat-7";

/// Its Claude agent is idle, and it has a reply nobody has read.
pub(in super::super) fn agent_running() -> World {
    with_the_agent(SessionStatus::Idle, &[])
}

pub(in super::super) fn agent_working() -> World {
    with_the_agent(SessionStatus::Running, &[])
}

/// Its turn is over, with two commands still running in the background.
pub(in super::super) fn agent_in_the_background() -> World {
    with_the_agent(SessionStatus::Background, &[TaskKind::Command, TaskKind::Monitor])
}

fn with_the_agent(status: SessionStatus, tasks: &[TaskKind]) -> World {
    let mut world = unread();
    let chat = world.sessions.iter_mut().find(|chat| chat.id == SessionId::from(OTHER_CHAT)).unwrap();
    chat.status = status;
    chat.agent_capabilities = running(AgentKind::Claude);
    let tasks = tasks.iter().enumerate().map(|(at, kind)| AgentTask::new(format!("task-{at}"), *kind));
    chat.background_tasks = tasks.collect();
    world
}
