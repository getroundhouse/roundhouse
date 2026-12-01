//! A line is kept without the images a tool sent back, since the CLI sends a read image twice in one line, in its
//! result and in its record of the read, as about a megabyte of base64. *Unconfirmed.*

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::event::ContentBlock;
use protocol::model::AttachmentId;
use serde_json::Value;

use super::each_string;

/// The CLI doesn't say what an image is called, and the call that read it names the file.
const NAME: &str = "image";

pub(super) struct Taken {
    pub(super) kept: NewAttachment,
    base64: String,
}

/// `blocks` must have been read from `content`, in the same order.
pub(super) fn take(content: Option<&Value>, blocks: &mut [ContentBlock]) -> Vec<Taken> {
    let Some(Value::Array(items)) = content else { return Vec::new() };
    let mut taken = Vec::new();
    for (block, item) in blocks.iter_mut().zip(items) {
        let ContentBlock::CallResult { images, .. } = block else { continue };
        let Some(Value::Array(parts)) = item.get("content") else { continue };
        for found in parts.iter().filter_map(image) {
            images.push(found.kept.attachment.clone());
            taken.push(found);
        }
    }
    taken
}

fn image(part: &Value) -> Option<Taken> {
    if part.get("type").and_then(Value::as_str) != Some("image") {
        return None;
    }
    let base64 = part.get("source")?.get("data")?.as_str()?;
    let data = AttachmentBytes::from_base64(base64)?;
    // Known by its bytes, as a prompt's file is, rather than by the type the CLI gives it.
    let media_type = MediaType::sniff(data.as_slice());
    if !media_type.is_bitmap() || media_type.check(data.as_slice()).is_err() {
        return None;
    }
    let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
    let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
    let attachment = Attachment { id, name: NAME.to_string(), media_type, size_bytes };
    Some(Taken { kept: NewAttachment { attachment, data }, base64: base64.to_string() })
}

/// A rebuild of the views finds each image among the session's attachments by its [`marker`].
pub(super) fn without(line: &Value, taken: &[Taken]) -> String {
    let mut line = line.clone();
    each_string(&mut line, &mut |text| {
        if let Some(found) = taken.iter().find(|found| found.base64 == *text) {
            *text = marker(&found.kept.attachment.id);
        }
    });
    line.to_string()
}

pub(super) fn marker(id: &AttachmentId) -> String {
    format!("attachment:{id}")
}
