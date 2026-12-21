//! The desktop app driven through its real UI, against a real hub, real workers and real git worktrees. Only the agent
//! is fake, as `tools/stand-ins/fake-claude/` scripts it. A test of only what the window draws opens on a fake hub's
//! fixed data instead, with `Ui::open_on`.

#![cfg(test)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod account_moves;
mod add_project;
mod add_project_creation;
mod agent_availability;
mod agent_restarts;
mod agent_selection;
mod all_files;
mod attachment_links;
mod attachments;
mod back_and_forward;
mod background;
mod cached_transcript;
mod catching_up;
mod changes;
mod changes_summary;
mod chat_questions;
mod chats;
mod checkout;
mod context;
mod core_loop;
mod diagnostics;
mod dictation;
mod diff_lines;
mod diff_ranges;
mod diff_read_again;
mod diff_reading;
mod directed;
mod drafts;
mod drawings;
mod file_bar;
mod file_comments;
mod file_editing;
mod file_lines;
mod file_links;
mod finding;
mod finding_changes;
mod follows;
#[cfg(target_os = "macos")]
mod gallery;
mod goals;
mod home;
mod home_order;
mod hub_switching;
mod hub_updates;
mod image_zoom;
mod images;
mod kept_while_written;
mod last_workspace;
mod lost_release;
#[cfg(target_os = "macos")]
mod marks;
mod menu_bar;
mod menus;
mod model_levels;
mod new_workspace;
mod not_known;
mod notifications;
mod other_hubs;
mod outline;
mod pairing;
mod palette;
mod pickers;
mod project_archive;
mod prompt_links;
mod proposal_rounds;
mod proposals;
mod pull_requests;
mod pushing;
mod questions;
mod queue;
mod quitting;
mod quitting_rrpc;
mod reconnecting;
mod references;
mod reply_images;
mod restart_now;
mod retrying;
mod scrolling;
mod settings;
mod setup;
mod sidebar;
mod sidebar_drag;
mod sidebar_fold;
mod sidebar_order;
mod sidebar_tabs;
mod sidebar_unread;
mod sidebars;
mod steering;
mod steps;
mod streaming;
mod subagent_tab;
mod subagents;
#[cfg(test)]
mod support;
mod terminals;
mod title_strip;
mod titles;
mod tool_reloads;
mod tool_servers;
mod tool_use;
mod tools;
mod turn_card;
mod typed_waits;
mod unread;
mod updating;
mod videos;
mod waits;
mod window_buttons;
mod window_place;
mod workspace_card;
