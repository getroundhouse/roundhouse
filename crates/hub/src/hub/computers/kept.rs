//! The commands agents are running on connected clients, and for a while how each one went.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::computer::{CommandResult, End, Refusal};
use protocol::model::{ClientDevice, CommandId, SessionId};
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

/// How long a result is kept, by the computer that ran it from when it ended, and here from when the hub heard.
pub(super) const KEPT: Duration = Duration::from_mins(15);
/// Each holds at most two of [`protocol::computer::MAX_OUTPUT_BYTES`].
const MOST_KEPT: usize = 64;
const AT_ONCE_IN_A_CHAT: usize = 8;

/// In memory only, for whoever waits on one.
#[derive(Default)]
pub(super) struct Commands(Mutex<HashMap<CommandId, Arc<Command>>>);

pub(super) struct Command {
    pub(super) id: CommandId,
    pub(super) chat: SessionId,
    pub(super) on: ClientDevice,
    pub(super) line: String,
    pub(super) folder: OnceLock<String>,
    pub(super) state: watch::Sender<CommandState>,
    pub(super) stop: watch::Sender<bool>,
    done_at: OnceLock<Instant>,
}

#[derive(Clone, Debug)]
pub(in crate::hub) enum CommandState {
    Starting,
    WaitingForPerson,
    Running,
    /// The desktop confirmed a start before the connection went away.
    Reconnecting,
    Done(Ran),
}

#[derive(Clone, Debug)]
pub(in crate::hub) enum Ran {
    Finished(CommandResult),
    /// Before it started.
    Stopped,
    LostAfterStart,
    Refused(Refusal),
}

pub(in crate::hub) struct CommandView {
    pub(in crate::hub) id: CommandId,
    pub(in crate::hub) on: ClientDevice,
    pub(in crate::hub) command: String,
    pub(in crate::hub) folder: Option<String>,
    pub(in crate::hub) state: CommandState,
}

impl Ran {
    pub(super) fn started(&self) -> bool {
        match self {
            Self::Finished(result) => !matches!(result.end, End::LaunchFailed(_)),
            Self::LostAfterStart => true,
            Self::Stopped | Self::Refused(_) => false,
        }
    }
}

impl CommandState {
    pub(super) fn started(&self) -> bool {
        match self {
            Self::Starting | Self::WaitingForPerson => false,
            Self::Running | Self::Reconnecting => true,
            Self::Done(ran) => ran.started(),
        }
    }

    fn is_done(&self) -> bool {
        matches!(self, Self::Done(_))
    }
}

impl Command {
    pub(super) fn new(id: CommandId, chat: SessionId, on: ClientDevice, line: String) -> Self {
        Self {
            id,
            chat,
            on,
            line,
            folder: OnceLock::new(),
            state: watch::Sender::new(CommandState::Starting),
            stop: watch::Sender::new(false),
            done_at: OnceLock::new(),
        }
    }

    pub(super) fn view(&self) -> CommandView {
        CommandView {
            id: self.id.clone(),
            on: self.on.clone(),
            command: self.line.clone(),
            folder: self.folder.get().cloned(),
            state: self.state.borrow().clone(),
        }
    }

    pub(super) async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(|stop| *stop).await;
    }

    /// Ends once its computer has said that it runs.
    pub(super) async fn runs(&self) {
        let _ = self.state.subscribe().wait_for(CommandState::started).await;
    }

    pub(super) async fn done(&self, until: Instant) {
        let mut state = self.state.subscribe();
        let _ = timeout_at(until, state.wait_for(CommandState::is_done)).await;
    }
}

impl Commands {
    fn expire(&self) {
        let mut commands = self.0.lock();
        commands.retain(|_, command| command.done_at.get().is_none_or(|at| at.elapsed() < KEPT));
        while commands.values().filter(|command| command.done_at.get().is_some()).count() > MOST_KEPT {
            let oldest = commands.iter().filter_map(|(id, command)| Some((*command.done_at.get()?, id.clone()))).min();
            let Some((_, oldest)) = oldest else { break };
            commands.remove(&oldest);
        }
    }

    /// Whoever waits for it hears how it went, whatever becomes of what's kept here.
    pub(super) fn finish(self: &Arc<Self>, command: &Command, ran: Ran) {
        let _ = command.done_at.set(Instant::now());
        command.state.send_replace(CommandState::Done(ran));
        self.expire();
        tokio::spawn(expire_once_kept(Arc::downgrade(self)));
    }

    /// Only the chat that requested a command can look it up.
    pub(super) fn of(&self, chat: &SessionId, id: &CommandId) -> Option<Arc<Command>> {
        self.expire();
        self.0.lock().get(id).filter(|command| command.chat == *chat).cloned()
    }

    pub(super) fn add(&self, command: Command) -> Result<(Arc<Command>, bool), Refusal> {
        self.expire();
        let mut commands = self.0.lock();
        if let Some(same) = commands.get(&command.id) {
            return Ok((Arc::clone(same), false));
        }
        let running = |other: &&Arc<Command>| other.chat == command.chat && other.done_at.get().is_none();
        if commands.values().filter(running).count() >= AT_ONCE_IN_A_CHAT {
            return Err(Refusal::Busy);
        }
        let command = Arc::new(command);
        commands.insert(command.id.clone(), Arc::clone(&command));
        Ok((command, true))
    }
}

/// Lets a result go on time even if no agent asks about a command again.
#[expect(clippy::disallowed_methods, reason = "a result is kept for this long")]
async fn expire_once_kept(commands: Weak<Commands>) {
    tokio::time::sleep(KEPT).await;
    if let Some(commands) = commands.upgrade() {
        commands.expire();
    }
}

#[cfg(test)]
mod tests {
    use protocol::computer::Output;

    use super::*;

    impl Commands {
        /// The one command that hasn't ended.
        pub(in super::super) fn only_running(&self) -> CommandId {
            let commands = self.0.lock();
            let mut running = commands.iter().filter(|(_, command)| command.done_at.get().is_none());
            let (id, _) = running.next().expect("a command to be running");
            assert!(running.next().is_none(), "more than one is running");
            id.clone()
        }

        /// As a restart does.
        #[cfg(unix)]
        pub(in super::super) fn forget_all(&self) {
            self.0.lock().clear();
        }

        fn held(&self) -> usize {
            self.0.lock().len()
        }
    }

    fn started(commands: &Commands, id: &str, chat: &str) -> Arc<Command> {
        let on = ClientDevice { id: "studio".into(), name: "Studio".into() };
        let (command, first) = commands.add(Command::new(id.into(), chat.into(), on, "make".to_owned())).unwrap();
        assert!(first);
        command
    }

    fn printed() -> Ran {
        let (stdout, stderr) = (Output::new(b"done".to_vec()), Output::new(Vec::new()));
        Ran::Finished(CommandResult { end: End::Exit(0), stdout, stderr, truncated: false })
    }

    #[expect(clippy::disallowed_methods, reason = "moves the paused clock past how long a result is kept")]
    #[tokio::test(start_paused = true)]
    async fn a_result_goes_after_a_while_with_no_agent_asking_and_a_running_command_stays() {
        let commands = Arc::new(Commands::default());
        let (command, _running) = (started(&commands, "a", "s"), started(&commands, "b", "s"));
        commands.finish(&command, printed());

        tokio::time::sleep(KEPT.saturating_sub(Duration::from_secs(1))).await;
        let kept = commands.held();
        tokio::time::sleep(Duration::from_secs(2)).await;

        assert_eq!((kept, commands.held()), (2, 1));
        assert_eq!(commands.only_running(), "b".into());
        let CommandState::Done(Ran::Finished(_)) = command.view().state else { panic!("a waiter lost its result") };
    }

    #[tokio::test]
    async fn results_past_the_most_kept_go_as_each_command_ends() {
        let commands = Arc::new(Commands::default());
        let running: Vec<_> = (0..MOST_KEPT + 3)
            .map(|n| started(&commands, &n.to_string(), &format!("chat {}", n / AT_ONCE_IN_A_CHAT)))
            .collect();

        for command in &running {
            commands.finish(command, printed());
        }

        assert_eq!(commands.held(), MOST_KEPT);
    }
}
