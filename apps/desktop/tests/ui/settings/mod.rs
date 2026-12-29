#![cfg(test)]

mod account_card;
mod account_rows;
mod agents;
mod agents_page;
mod codex;
mod credentials;
mod git;
mod git_app;
mod git_app_rows;
mod git_blocked;
mod git_sign_in;
mod hub_permissions;
mod hub_switches;
mod installations;
mod machines;
mod made_up;
mod mcp_oauth;
mod mcp_recovery;
/// Only a Mac has a Permissions page.
#[cfg(target_os = "macos")]
mod permissions;
mod project_name;
mod providers;
mod roundhouse_link;
mod search;
mod tool_server_check;
mod tool_server_edit;
mod tool_server_saves;
mod tool_servers;
mod tool_sign_in;
mod updates;
pub(crate) use tool_sign_in::signed_in_elsewhere;

mod changing;
pub(crate) use changing::open_settings;
use changing::settings_showing;
use hub_switches::KEEP_AWAKE;
