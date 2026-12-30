//! Each is valid from the fewest arguments, and a test sets what it's about with struct update syntax, so a field added
//! to a record changes its builder here rather than every test. A block is an enum's variant, which that syntax can't
//! set, so a block has a builder for each shape tests make.

mod aws;
pub use aws::aws_role;

pub mod mcp;
mod pr_wait;
mod proposal;
pub use pr_wait::{checked, pull_request, pull_request_wait, pull_requests_of, pull_requests_of_mut, start_follow};
pub use proposal::proposal;

mod references;
pub use references::issue;

mod repo;
pub use repo::{github_repository_said, project};

mod typed;
pub use typed::{
    command_output, image, typed_call, typed_command, typed_denied, typed_request, typed_result, typed_subagent,
    with_images,
};

mod open_chat;
pub use open_chat::{chat_meta, open_chat};

mod builders;
pub use builders::{
    ApprovalRequest, account, allow_once, approval_request, approve_plan, asking, cancelled, child_worktree,
    claude_default, conversation_opened, decided, deny, event, github_account, github_app, github_sign_in, github_user,
    plan, question, request_failed, started_claiming, subagent, subagent_started, to_run, turn_ended, turn_init,
    workspace,
};

mod tool_server;
pub use tool_server::{
    chat_with_tool_servers, tool_server, tool_server_needing_sign_in, tool_server_wanting_more_access,
};

pub mod events;
pub mod limits;
pub mod observed;

mod files;
pub use files::{PNG, WEBM_START, webm};

mod decisions;
pub use decisions::passed_decisions;

mod modes;
pub use modes::{claude, claude_claims, claude_models, full_access, modes, offer, plan_mode};

mod item;
pub use item::item;

mod on_computer;
pub use on_computer::{OnComputer, on_computer};

mod chat_lists;
pub use chat_lists::{chat_reference, chat_row, workspace_row};
