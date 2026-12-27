pub(crate) mod accounts;
mod add_project;
pub(super) mod chat_servers;
mod github;
mod github_apps;
mod github_gh;
mod images;
mod lines;
pub(crate) mod providers;
mod restarts;
mod summarized;
mod tool_servers;
mod working;

pub(super) use accounts::{
    accounts, automatic, context_held_login, context_in_reserve, context_placed_automatically, context_to_move,
    every_account_out, needs_an_account, none_found, plan_login, plan_usage, reserves, with_plan,
};
pub(super) use add_project::{
    archived_projects, repositories_reading, repositories_seen, repositories_unread, repository_gone, separate_files,
    several_repositories,
};
pub(super) use chat_servers::{
    chat_servers, chat_servers_background, chat_servers_edited, chat_servers_to_sign_in_to, chat_servers_turn_ends,
    chat_servers_wanting_more_access, chat_with_a_server,
};
pub(super) use github::{
    github_accounts, github_default_ended, github_no_default, github_sign_in_approved, github_sign_in_refused,
    github_signing_in, github_unnamed, no_github_accounts,
};
pub(super) use github_apps::{
    github_app_installed, github_app_not_installed, github_app_not_looked, github_app_renewing,
};
pub(super) use github_gh::{
    github_gh_default, github_gh_logged_out, github_gh_offered, github_gh_other_user, github_gh_refused,
    github_gh_unread,
};
pub(super) use lines::with_lines;
pub(super) use providers::{
    failed_test, for_images, matching_names, providers_gh_logged_out, providers_hub_is_a_bot, providers_key_differs,
    providers_managed, providers_no_gh, providers_no_key, providers_project_account, providers_ssh,
    running_with_accounts, shared, testing, with_history,
};
pub(super) use restarts::{agent_in_the_background, agent_running, agent_working};
pub(super) use summarized::summarized;
pub(super) use tool_servers::{
    no_tool_sign_in, oauth_clients, older_tool_servers, one_tool_server, open_tool_server, rejected_credentials,
    tool_server_asked, tool_server_key_refused, tool_server_refused, tool_server_unreached, tool_servers,
    tool_servers_to_edit, tool_sign_in_refused, tool_sign_in_waiting,
};
pub(super) use working::{
    calls_and_follows, chat_start, directed, followed_pull_request, following_pull_request,
    news_queued_during_an_approval, queue_held, queued, queued_compaction, several_follows, start_queued, steered,
    steered_thinking, streaming, streaming_on, thinking_streaming, waiting_on_checks, waiting_on_stacks,
    working_background, workspace_start,
};

pub(crate) mod scenarios;
#[cfg(test)]
pub(super) use images::codex_images;
pub(super) use images::{attachments, made_image, read_image};
pub(super) use scenarios::{
    archiving, chat_tabs, chat_world, closed_chats, context, context_capped, context_with_a_models_limit,
    context_without_limits, conversation, converse, diff, finished_chat, finishing_update, hub_update_found,
    in_plan_mode, own_hub, planning, setup_failed, sidebar, titled, unread, unread_titled, updates_itself, videos,
    with_all_agents, with_opus_draft,
};
