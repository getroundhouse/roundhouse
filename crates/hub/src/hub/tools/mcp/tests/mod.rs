use protocol::fixtures::mcp::{body, code, headers, offering_tasks, request, said};
use protocol::mcp::{Answer, CAPABILITIES_KEY, Headers, LEGACY, Reply, Said, TASKS, VERSION, VERSION_KEY};

use super::roundhouse::Tool;
use super::*;
mod answering;
mod archive_after_turn;
mod chat_questions;
mod chats;
mod controls;
mod current;
mod diagnostics;
mod discovery;
mod legacy;
mod messages;
mod models;
mod proposing;
mod reads;
mod receipts;
#[cfg(unix)]
mod remote_commands;
mod review;
mod settings;
mod sidebar;
mod support;
mod telemetry;
use support::{Server, answered};
