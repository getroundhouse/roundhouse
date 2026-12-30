use protocol::event::{AgentTask, TaskKind};
use protocol::model::{AgentKind, ChatId};
use test_hub::TestHub;

use super::chat_servers::running;
use super::scenarios::unread;

/// The screen's other chat, the seventh made, whose tab the screens open the menu of.
const OTHER_CHAT: &str = "chat-7";

/// Its Claude agent is idle, and it has a reply nobody has read.
pub(in super::super) fn agent_running() -> TestHub {
    let hub = unread();
    hub.set_agent(&ChatId::from(OTHER_CHAT), |agent| agent.capabilities = running(AgentKind::Claude));
    hub
}

pub(in super::super) fn agent_working() -> TestHub {
    let hub = agent_running();
    hub.working(&ChatId::from(OTHER_CHAT));
    hub
}

/// Its turn is over, with two commands still running in the background.
pub(in super::super) fn agent_in_the_background() -> TestHub {
    let hub = agent_running();
    let tasks = vec![AgentTask::new("task-0", TaskKind::Command), AgentTask::new("task-1", TaskKind::Monitor)];
    hub.set_tasks(&ChatId::from(OTHER_CHAT), tasks);
    hub
}
