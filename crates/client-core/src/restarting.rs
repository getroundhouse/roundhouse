//! What a client asks before restarting a chat's agent, once the hub has refused to stop what it's doing without
//! being told to.

use protocol::event::TaskKind;
use protocol::model::Session;

use crate::calls::count;

const PICKS_UP: &str = "The conversation picks up where it was.";

/// Where the restart was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restarting {
    /// The chat's menu.
    TheAgent,
    /// The round arrow of a server the agent doesn't have yet, by the person's name for it.
    ToReload(String),
}

impl Restarting {
    /// Says what restarting stops, from the chat as it stands: its turn, or else its commands in the background. A
    /// wait isn't one, since the hub keeps it through a restart.
    pub fn stops(&self, session: &Session) -> String {
        let commands = session.background_tasks.iter().filter(|task| task.kind != TaskKind::Wait).count();
        if commands > 0 && !session.status.in_turn() {
            let them = if commands == 1 { "it" } else { "them" };
            let running = count(commands, "command", "commands");
            return format!("It has {running} running in the background, and restarting stops {them}. {PICKS_UP}");
        }
        match self {
            Restarting::TheAgent => format!("It's working, and restarting stops its turn. {PICKS_UP}"),
            Restarting::ToReload(server) => {
                format!("Reloading {server} restarts the agent, which stops its turn. {PICKS_UP}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::AgentTask;
    use protocol::fixtures;
    use protocol::model::SessionStatus;

    use super::*;

    fn chat(status: SessionStatus, tasks: &[TaskKind]) -> Session {
        let background_tasks = tasks.iter().enumerate().map(|(at, kind)| AgentTask::new(format!("t-{at}"), *kind));
        Session { status, background_tasks: background_tasks.collect(), ..fixtures::session("s") }
    }

    #[test]
    fn it_names_the_turn_it_stops_or_else_the_commands_in_the_background() {
        let menu = Restarting::TheAgent;
        let reload = Restarting::ToReload("Brilliant".into());
        let two = [TaskKind::Command, TaskKind::Monitor, TaskKind::Wait];

        assert_eq!(
            menu.stops(&chat(SessionStatus::Running, &two)),
            "It's working, and restarting stops its turn. The conversation picks up where it was.",
            "a turn, whatever runs beside it"
        );
        assert_eq!(
            reload.stops(&chat(SessionStatus::WaitingApproval, &[])),
            "Reloading Brilliant restarts the agent, which stops its turn. The conversation picks up where it was."
        );
        let background = chat(SessionStatus::Background, &two);
        let commands = "It has 2 commands running in the background, and restarting stops them. The conversation \
                        picks up where it was.";
        assert_eq!((menu.stops(&background), reload.stops(&background)), (commands.into(), commands.into()));
        assert_eq!(
            menu.stops(&chat(SessionStatus::Background, &[TaskKind::Command])),
            "It has 1 command running in the background, and restarting stops it. The conversation picks up where it \
             was."
        );
    }
}
