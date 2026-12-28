//! An agent whose turns are a test's own closures. The worker's real session owner runs it, as it does any CLI.

mod capabilities;
mod chats;
mod gate;
mod host;
mod process;
mod turn;

pub use capabilities::scripted_capabilities;
pub(crate) use chats::ServedChats;
pub use gate::AgentGate;
pub use host::{ScriptedAgents, TitleHook};
pub use turn::AgentTurn;
