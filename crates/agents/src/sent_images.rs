//! An image a tool sent back in base64 is kept as an attachment of the session, and the line that held it is kept
//! without it, since one screenshot is hundreds of kilobytes of base64, and a CLI can send it twice in one line.

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::model::AttachmentId;
use serde_json::Value;

pub(crate) struct Taken {
    pub(crate) kept: NewAttachment,
    base64: String,
}

/// A CLI doesn't say what a tool's image is called, and the call names the tool, or the file it read.
const NAME: &str = "image";

/// `None` for bytes that aren't an image a model can see, whatever the CLI said they were.
pub(crate) fn taken(base64: &str) -> Option<Taken> {
    let kept = attachment(AttachmentBytes::from_base64(base64)?)?;
    Some(Taken { kept, base64: base64.to_string() })
}

/// An image a CLI saved to a file rather than send, by the file's bytes. `None` as [`taken`] is.
pub(crate) fn kept(bytes: Vec<u8>) -> Option<NewAttachment> {
    attachment(AttachmentBytes::new(bytes))
}

fn attachment(data: AttachmentBytes) -> Option<NewAttachment> {
    // Known by its bytes, as a prompt's file is, rather than by the type the CLI gives it.
    let media_type = MediaType::sniff(data.as_slice());
    if !media_type.is_bitmap() || media_type.check(data.as_slice()).is_err() {
        return None;
    }
    let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
    let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
    let attachment = Attachment { id, name: NAME.to_string(), media_type, size_bytes };
    Some(NewAttachment { attachment, data })
}

/// The line as it's kept, with each image's base64 replaced by its [`marker`], which names the attachment it's kept as.
pub(crate) fn without(line: &Value, taken: &[Taken]) -> String {
    let mut line = line.clone();
    each_string(&mut line, &mut |text| {
        if let Some(found) = taken.iter().find(|found| found.base64 == *text) {
            *text = marker(&found.kept.attachment.id);
        }
    });
    line.to_string()
}

pub(crate) fn marker(id: &AttachmentId) -> String {
    format!("attachment:{id}")
}

pub(crate) fn each_string(value: &mut Value, change: &mut impl FnMut(&mut String)) {
    match value {
        Value::String(text) => change(text),
        Value::Array(items) => items.iter_mut().for_each(|item| each_string(item, change)),
        Value::Object(fields) => fields.values_mut().for_each(|field| each_string(field, change)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
