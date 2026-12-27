//! Tests only on Unix stand in for a hub on a Unix socket, or reach what the hub runs with a signal or `ps`, which the
//! tests have no way of on Windows yet, but for `attaching` and `hub_copies`, as only Unix's earlier builds left a
//! worker listening.

#![cfg(test)]

mod accounts;
mod allowing_tools;
mod approvals;
#[cfg(unix)]
mod attaching;
mod attachments;
#[cfg(unix)]
mod background;
mod browser;
mod carrying_on;
#[cfg(unix)]
mod changes_watch;
mod chat_accounts;
mod chats;
mod claiming;
#[cfg(unix)]
mod client_restart;
mod codex;
mod compacting;
#[cfg(target_os = "macos")]
mod computer;
#[cfg(unix)]
mod connected_computers;
#[cfg(unix)]
mod connection;
mod context;
mod core_loop;
mod cut_off;
mod dialed_clients;
mod dialing;
mod disconnected;
mod drafts;
mod dropped;
mod environment;
mod failing;
mod feed;
#[cfg(unix)]
mod finding_a_hub;
mod floors;
mod git_credential;
mod github_accounts;
#[cfg(unix)]
mod hub_copies;
mod hub_settings;
mod instructions;
mod launch_flags;
mod local_storage;
mod logins;
mod mac_permissions;
mod misbehaving_worker;
mod model_and_mode;
mod model_discovery;
mod moves_cut_short;
mod new_workspace;
#[cfg(unix)]
mod other_builds;
mod process_usage;
#[cfg(unix)]
mod processes_going_away;
mod projects;
mod proposals;
mod providers;
mod pull_requests;
mod questions;
mod queueing;
mod reads;
mod records_kept;
mod repos;
mod restarting;
#[cfg(unix)]
mod setup;
#[cfg(unix)]
mod started_workspaces;
#[cfg(target_os = "macos")]
mod staying_awake;
#[cfg(unix)]
mod steering;
#[cfg(unix)]
mod stopping_the_hub;
mod subagents;
#[cfg(test)]
mod support;
#[cfg(unix)]
mod terminals;
mod titles;
mod tool_reloads;
mod tool_server_changes;
mod tool_server_checks;
mod tool_server_edits;
mod tool_servers;
#[cfg(unix)]
mod tools;
mod using_apps;
mod worker_computer;
mod worker_listener;
#[cfg(unix)]
mod worker_preflight;
mod worker_reconnect;
mod worker_seven;
mod worker_state;
#[cfg(unix)]
mod workspace_lines;
mod workspaces;
