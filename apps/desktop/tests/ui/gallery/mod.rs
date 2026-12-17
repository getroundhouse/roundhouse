//! Every screen of the app, drawn from made-up data with a fake hub the real app connects to, and checked against its
//! approved image in `docs/spec/screens/`. What each screen looks like now goes in `.context/gallery/` at the repo's
//! root.

#![cfg(test)]

mod add_project_screens;
mod agent_picker;
mod approval_chats;
mod archive_screens;
mod background_chats;
mod banner_kinds;
mod bar_kinds;
mod baselines;
mod browser_chats;
mod cache_screens;
mod call_screens;
mod capture;
mod cards;
mod clips;
mod codex_screens;
mod compaction_chats;
mod component_screens;
mod components_approved;
mod context_screens;
mod conversation_chats;
mod copied_questions;
mod dialog_widths;
mod dictation_screens;
mod diff_screens;
mod drawing_files;
mod elsewhere_strip;
mod empty_kinds;
mod failure_chats;
mod failures_in_a_row;
mod file_chats;
mod finding;
mod frame;
mod git_app_screens;
mod git_screens;
mod goal_screens;
mod headless;
mod home_screens;
mod icon;
mod image_chats;
mod image_files;
mod lines;
mod long_chats;
mod mark_states;
mod oauth_screens;
mod own_turn_chats;
mod palette_screens;
mod patch;
mod pictures;
mod places;
mod prompt_screens;
mod proposal_chats;
mod provider_screens;
mod pull_requests;
mod reference_screens;
mod restart_screens;
mod screens;
mod settings_screens;
mod sidebar_screens;
mod small_things;
mod steps;
mod steps_screens;
mod subagent_chats;
mod tall_image;
mod terminal_screens;
mod tool_chats;
mod tool_screens;
mod tool_server_screens;
mod turn_screens;
mod typed_chats;
mod unseen_screens;
mod update_screens;
mod weights;
mod windows;
mod workspace_screens;
mod worktree;
mod worlds;

mod screens_approved;

mod button_states;

mod key_kinds;
mod list_rows;

mod toggle_states;
mod tooltips;

mod switch_kinds;
mod tab_widths;

mod menu_rows;
mod microphone_screens;

mod field_states;

mod settings_pages;
