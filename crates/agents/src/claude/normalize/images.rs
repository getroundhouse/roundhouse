//! A line is kept without the images a tool sent back, since the CLI sends a read image twice in one line, in its
//! result and in its record of the read, as about a megabyte of base64. *Unconfirmed.*

use protocol::event::ContentBlock;
use serde_json::Value;

#[cfg(test)]
pub(super) use crate::sent_images::marker;
pub(super) use crate::sent_images::{Taken, without};

/// The CLI doesn't say what an image is called, and the call that read it names the file.
const NAME: &str = "image";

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
    crate::sent_images::taken(part.get("source")?.get("data")?.as_str()?, NAME)
}
