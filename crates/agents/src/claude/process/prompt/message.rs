use protocol::attachment::{AttachmentBytes, AttachmentFile, MediaType};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

/// Reads the files it gives in full, so it's called off the async threads.
pub(in super::super) fn user_message(prompt: &Prompt<AttachmentFile>, hidden_context: Option<&str>) -> Value {
    let mut content: Vec<Value> =
        crate::told::before(prompt, hidden_context).map(|told| json!({"type": "text", "text": told})).collect();
    content.extend(crate::attachments::file_content_blocks(prompt, image_block));
    user_line_saying(content, prompt)
}

/// A spoken prompt always says something, so its how-to-talk text is never all there is.
pub(in crate::claude) fn user_line_saying<F>(mut content: Vec<Value>, prompt: &Prompt<F>) -> Value {
    if prompt.says_anything() || content.is_empty() {
        content.push(json!({"type": "text", "text": prompt.text}));
    }
    user_line(content)
}

fn user_line(content: Vec<Value>) -> Value {
    json!({
        "type": "user",
        "session_id": "",
        "parent_tool_use_id": null,
        "message": {"role": "user", "content": Value::Array(content)},
    })
}

pub(in crate::claude) fn image_block(media_type: MediaType, data: &AttachmentBytes) -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": media_type.mime(), "data": data.to_base64()}})
}
