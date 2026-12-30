use protocol::capability::calls::CallOutput;
use protocol::event::ContentBlock;
use serde_json::Value;

use super::super::typed;
use super::{advisor, result_text, str_of, string_of};

pub(super) fn read(content: Option<&Value>) -> Vec<ContentBlock> {
    match content {
        Some(Value::String(text)) => vec![ContentBlock::text(text.clone())],
        Some(Value::Array(items)) => items.iter().map(block).collect(),
        _ => Vec::new(),
    }
}

fn block(value: &Value) -> ContentBlock {
    match str_of(value, "type") {
        Some("text") => ContentBlock::text(string_of(value, "text").unwrap_or_default()),
        Some("thinking") => ContentBlock::Thinking {
            form: Some(crate::claude::claims::THINKING),
            text: string_of(value, "thinking").unwrap_or_default(),
        },
        // A tool the API runs itself, such as the advisor, is called the same way.
        Some("tool_use" | "server_tool_use") => ContentBlock::Call {
            id: string_of(value, "id").unwrap_or_default().into(),
            call: typed::call(
                &string_of(value, "name").unwrap_or_default(),
                value.get("input").unwrap_or(&Value::Null),
            ),
        },
        // In the CLI's words, which `typed::say` reads once it knows the call.
        Some("tool_result") => ContentBlock::CallResult {
            tool_use_id: string_of(value, "tool_use_id").unwrap_or_default().into(),
            output: CallOutput::Words { text: result_text::read(value.get("content")) },
            is_error: value.get("is_error").and_then(Value::as_bool).unwrap_or(false),
            denied: None,
            // Only a user line's results have images, and `images` takes them from it.
            images: Vec::new(),
        },
        Some("advisor_tool_result") => advisor::result(value),
        Some("image") => {
            ContentBlock::Image { media_type: value.get("source").and_then(|s| string_of(s, "media_type")) }
        }
        _ => ContentBlock::Unknown,
    }
}
