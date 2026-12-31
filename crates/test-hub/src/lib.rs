//! In-process real `hub::Hub` harness for client, gallery, and UI tests.
//!
//! Runs the production hub backed by in-memory SQLite (`vfs=memdb`), in-memory storage and live host seams,
//! full-duplex in-memory stand-in workers (`test-worker`), and a cross-platform in-memory client pipe.

mod agent;
pub mod answers;
mod asking;
mod attachments;
mod builder;
mod chat_reads;
mod chats;
mod chosen;
mod connections;
mod harness;
mod history;
mod images;
mod integrations;
mod laws;
mod observing;
mod pipe;
mod project_fixtures;
mod renaming;
mod runtime;
mod settings;
mod stand_ins;
pub mod starts;
mod tool_servers;
pub mod wire;

pub use agent::ask_about_call;
pub use attachments::AttachmentsHandle;
pub use builder::{BUILD, BUILD_NUMBER, HOUR_MS, HubBuild, NOW_MS, TestHubBuilder, hub_on_store};
pub use chat_reads::{background, chat_meta, listed_chat, open_approvals, queue};
pub use harness::TestHub;
pub use history::Turn;
pub use hub::{
    AgentOffer, GhRead, GithubAnswer, GithubGate, GithubInstalled, GithubPullRequestState, GithubPullRequests,
    GithubRepositories, GithubScript, GithubStandIn, ModelSource, PreflightAnswer, ToolServerAsks, ToolServerGate,
    ToolServerPage, ToolServerPerson, ToolServerRefreshing, ToolServerRegisters, ToolServerSaysAllowed,
    ToolServerScript, ToolServerStandIn, ToolServerWants,
};
pub use integrations::{GhHandle, HeldWorker, PairingHandle, SshHandle};
pub use project_fixtures::{
    active_workspaces, add_checkout, add_project, composer_draft, create_chat, create_from_draft, create_workspace,
    decision_draft, listed_chats, listed_comments, listed_terminals, listed_workspaces, related_records, save_composer,
    workspace_detail,
};
pub use protocol::fixtures::events;
pub use renaming::{rename_chat, rename_workspace};
pub use runtime::{block_on, live_tasks};
pub use settings::{AccountsHandle, GithubHandle};

// Keep `release-guard/testing` live so workspace feature unification trips shipped release binaries.
const _: bool = release_guard::TESTING_ENABLED;
pub use stand_ins::{GhStandIn, PAIRING_CODE};
pub use test_worker::{
    AgentGate, AgentTurn, BuildAsked, Call, ExecutionCommand, ScriptedAgents, TerminalShows, WorkerAnswer,
    WorkerHandle, WorkerReads, WorktreeFilesState, WorktreeTexts, file_diff_of_diff, scripted_capabilities,
    summary_of_diff,
};
pub use tool_servers::ToolServersHandle;
pub use wire::{Asked, Following, HangsUp, HeldList, SUBMIT, WireAction, WireRule, WireRules};
