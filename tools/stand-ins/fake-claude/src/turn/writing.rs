use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde_json::{Value, json};

use crate::{Config, Input, Out, Prompt, cache, emit, pause};

#[derive(Clone, Copy)]
pub(crate) enum Block {
    Text,
    Thinking,
}

impl Block {
    pub(super) fn name(self) -> &'static str {
        match self {
            Block::Text => "text",
            Block::Thinking => "thinking",
        }
    }
}

static MESSAGES: AtomicU32 = AtomicU32::new(0);

/// Unique within a session, as the real CLI's are, so it counts across turns, and names the process, since a resumed
/// conversation is another.
pub(crate) fn message_id() -> String {
    let number = MESSAGES.fetch_add(1, Ordering::Relaxed) + 1;
    format!("msg_fake_{}_{number}", std::process::id())
}

pub(crate) struct Writing {
    id: String,
    block: Block,
    text: String,
}

pub(crate) struct Turn<'a> {
    pub(crate) config: &'a Config,
    pub(crate) out: &'a Out,
    pub(crate) within: Option<Within<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Within<'a> {
    pub(crate) call: &'a str,
    /// Named as `agent_id` by its messages and results, as the real CLI's are, but not by streamed events, since the
    /// real CLI's weren't seen to.
    pub(crate) task: &'a str,
}

impl Turn<'_> {
    pub(crate) fn parent(&self) -> Option<&str> {
        self.within.map(|within| within.call)
    }

    pub(crate) fn named(&self, mut line: Value) -> Value {
        if let Some(within) = self.within {
            line["agent_id"] = within.task.into();
        }
        line
    }

    pub(crate) fn stream_event(&self, message_id: &str, event: Value) {
        emit(
            self.out,
            json!({"type":"stream_event","event":event,"session_id":self.config.session_id,
            "parent_tool_use_id":self.parent(),"api_message_id":message_id}),
        );
    }

    pub(crate) fn finish_message(&self, message_id: &str, block: Value) {
        emit(
            self.out,
            self.named(json!({"type":"assistant","message":{"id":message_id,"model":"fake-model","role":"assistant",
            "content":[block]},"parent_tool_use_id":self.parent(),"session_id":self.config.session_id})),
        );
    }

    /// Returns true if interrupted part way.
    pub(crate) fn say(
        &mut self,
        block: Block,
        chunks: impl IntoIterator<Item = String>,
        gap: Duration,
        rx: &Receiver<Input>,
        queued: &mut VecDeque<Prompt>,
        eof: &mut bool,
    ) -> bool {
        let mut writing = self.start_writing(block);
        for chunk in chunks {
            self.write(&mut writing, chunk);
            if gap > Duration::ZERO && pause(rx, gap, queued, eof) {
                return true;
            }
        }
        self.finish_writing(writing);
        false
    }

    pub(crate) fn start_writing(&self, block: Block) -> Writing {
        let id = message_id();
        cache::message_start(self, &id);
        let name = block.name();
        self.stream_event(&id, json!({"type":"content_block_start","index":0,"content_block":{"type":name,(name):""}}));
        Writing { id, block, text: String::new() }
    }

    pub(crate) fn write(&self, writing: &mut Writing, chunk: String) {
        let name = writing.block.name();
        let delta = json!({"type":format!("{name}_delta"),(name):chunk});
        self.stream_event(&writing.id, json!({"type":"content_block_delta","index":0,"delta":delta}));
        writing.text.push_str(&chunk);
    }

    pub(crate) fn finish_writing(&self, writing: Writing) {
        let name = writing.block.name();
        // The real CLI sends the finished block before content_block_stop.
        self.finish_message(&writing.id, json!({"type":name,(name):writing.text}));
        self.stream_event(&writing.id, json!({"type":"content_block_stop","index":0}));
        self.stream_event(&writing.id, json!({"type":"message_stop"}));
    }

    pub(crate) fn named_tool_use(&mut self, name: &str, input: Value) -> String {
        let id = message_id();
        let tool_use_id = format!("toolu_{id}");
        self.finish_message(&id, json!({"type":"tool_use","id":tool_use_id,"name":name,"input":input}));
        tool_use_id
    }

    pub(crate) fn tool_use(&mut self, command: &str) -> String {
        let id = message_id();
        let tool_use_id = format!("toolu_{id}");
        self.finish_message(&id, json!({"type":"tool_use","id":tool_use_id,"name":"Bash","input":{"command":command}}));
        tool_use_id
    }

    pub(crate) fn tool_result(&self, tool_use_id: &str, content: &str, is_error: bool) {
        emit(self.out, self.result_line(tool_use_id, content, is_error));
    }

    /// Writes a denied tool's result, with the mark the real CLI puts beside it, as `claude_full_access.jsonl` has it.
    pub(crate) fn denied_result(&self, tool_use_id: &str, message: &str) {
        let mut line = self.result_line(tool_use_id, message, true);
        let rejected = json!({"decision":"reject","source":"user_reject"});
        line["tool_result_meta"] = json!([{"id":tool_use_id,"permission_decision":rejected}]);
        emit(self.out, line);
    }

    pub(crate) fn result_line(&self, tool_use_id: &str, content: &str, is_error: bool) -> serde_json::Value {
        self.result_line_of(tool_use_id, json!(content), is_error)
    }

    /// A result with images, as the real CLI writes one in blocks. An MCP tool's image is a block as the API's, as a
    /// `Read` of an image's is, which `docs/reference/claude-cli.md` says where it was seen.
    pub(crate) fn tool_result_blocks(&self, tool_use_id: &str, blocks: serde_json::Value, is_error: bool) {
        emit(self.out, self.result_line_of(tool_use_id, blocks, is_error));
    }

    fn result_line_of(&self, tool_use_id: &str, content: serde_json::Value, is_error: bool) -> serde_json::Value {
        self.named(json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result",
        "tool_use_id":tool_use_id,"content":content,"is_error":is_error}]},"parent_tool_use_id":self.parent(),
        "session_id":self.config.session_id}))
    }
}
