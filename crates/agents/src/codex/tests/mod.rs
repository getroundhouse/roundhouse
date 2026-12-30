#![cfg(test)]
mod active_goal;
mod approvals;
mod background;
mod commands;
mod compaction;
mod decisions;
mod elicitation;
mod forms;
mod goals;
mod handoff;
mod harness;
#[cfg(unix)]
mod held_output;
mod images;
mod items;
mod lifecycle;
mod notices;
mod plans;
mod reports;
mod retries;
mod script;
mod stalled_cancel;
mod stalled_input;
mod starting;
mod streaming;
mod subagents;
mod thinking;
mod told;
mod tool_servers;
mod transitions;
#[cfg(unix)]
mod unseen_exit;
mod usage;
