use protocol::attachment::{AttachmentBytes, AttachmentFile, MediaType};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

/// The most image bytes one prompt gives in itself, which keeps its line to the CLI to about 43 MB as base64. An image
/// past that is opened from the worktree.
pub(crate) const INLINE_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
/// About 8,000 tokens. A longer text file is opened from the worktree, where the agent can search it rather than
/// take all of it in.
const INLINE_TEXT_BYTES: u64 = 32 * 1024;
const CLOSING_TAG: &str = "</attachment>";

/// Reads files from disk, so callers call it off the async runtime's threads.
pub(crate) fn file_content_blocks(
    prompt: &Prompt<AttachmentFile>,
    image_block: impl Fn(MediaType, &AttachmentBytes) -> Value,
) -> Vec<Value> {
    let mut images_left = INLINE_IMAGE_BYTES;
    let mut blocks = Vec::new();
    for file in &prompt.files {
        let attachment = &file.attachment;
        if attachment.media_type.is_bitmap()
            && attachment.size_bytes <= images_left
            && let Ok(bytes) = std::fs::read(&file.path)
        {
            images_left -= attachment.size_bytes;
            blocks.push(image_block(attachment.media_type, &AttachmentBytes::new(bytes)));
        }
        blocks.push(json!({ "type": "text", "text": tag(file) }));
    }
    blocks
}

pub(crate) fn may_inline_text(file: &AttachmentFile) -> bool {
    file.attachment.media_type.is_text() && file.attachment.size_bytes <= INLINE_TEXT_BYTES
}

/// Reads a short text file from disk. A file that can't be read or would end its tag goes only by its path.
pub(crate) fn tag(file: &AttachmentFile) -> String {
    let (name, path) = (escape(&file.attachment.name), escape(&file.path));
    if may_inline_text(file)
        && let Ok(bytes) = std::fs::read(&file.path)
    {
        let text = String::from_utf8_lossy(&bytes);
        if !text.contains(CLOSING_TAG) {
            return format!("<attachment name=\"{name}\" path=\"{path}\">\n{text}\n{CLOSING_TAG}");
        }
    }
    format!("<attachment name=\"{name}\" path=\"{path}\" />")
}

/// Escapes quotes, so a path can't end the quotes it's in. A name has no quotes in it, as `file_name` keeps it.
fn escape(text: &str) -> String {
    text.replace('"', "&quot;")
}
