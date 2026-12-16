use protocol::fixtures::mcp::{body, code, headers, offering_tasks, request, said};
use protocol::mcp::{Answer, CAPABILITIES_KEY, Headers, LEGACY, Reply, Said, TASKS, VERSION, VERSION_KEY};

use super::roundhouse::Tool;
use super::*;
mod answering;
mod archive_after_turn;
mod chat_questions;
mod chats;
mod control_retries;
mod controls;
mod current;
mod discovery;
mod legacy;
mod messages;
mod proposing;
mod reads;
mod support;
use support::{Server, answered};
