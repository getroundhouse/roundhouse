//! Settings pages and the actions they send back to the window.
mod choices;
mod installations;
mod logins;
mod navigation;
mod project;
mod providers;
mod scripts;
mod variables;

pub use installations::{Cli, Installation};
pub use logins::{AccountForm, AgentAction, AgentPage, Agents, Login, MachineLogin};
pub use navigation::Handle;
pub use project::Machines;
pub use providers::{Connections, ProviderAction, ProviderPage};
pub use scripts::{Commands, SaveScripts, ScriptDraft, WorkspaceScripts};
pub use variables::ScriptContext;
