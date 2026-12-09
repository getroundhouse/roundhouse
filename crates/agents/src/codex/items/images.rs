//! Codex names an image only by its path, so the adapter keeps the file's bytes as an attachment of the session, which
//! the chat draws after the file is gone.

use std::path::Path;

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment, describe_size, file_name};
use protocol::capability::calls::call::{GenerateImage, ViewImage};
use protocol::capability::calls::{Call, CallOutput};
use protocol::model::AttachmentId;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncReadExt as _;

use super::native::Status;

/// Far bigger than a screenshot or an image Codex makes, as the worker reads an image an agent's text links to.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

pub(super) struct Kept {
    pub(super) output: CallOutput,
    pub(super) images: Vec<NewAttachment>,
}

pub(super) fn look(path: String) -> Call {
    Call::ViewImage(ViewImage { path })
}

pub(super) async fn looked_at(path: &str) -> Kept {
    Kept::of(path, None).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Made {
    pub(super) id: String,
    status: String,
    #[serde(default)]
    revised_prompt: Option<String>,
    #[serde(default)]
    saved_path: Option<String>,
    #[serde(default)]
    input_images: Vec<InputImage>,
    #[serde(default)]
    failure: Option<Value>,
}

#[derive(Deserialize)]
struct InputImage {
    path: String,
}

impl Made {
    /// As it starts, Codex hasn't said the prompt or the images it's made from, so they're empty.
    pub(super) fn call(&self) -> Call {
        let from = self.input_images.iter().map(|image| image.path.clone()).collect();
        Call::GenerateImage(GenerateImage { prompt: self.revised_prompt.clone().unwrap_or_default(), from })
    }

    /// Codex completes the item whether the image was made or not.
    pub(super) fn ended(&self) -> Status {
        if self.status == "failed" || self.failure.is_some() { Status::Failed } else { Status::Completed }
    }

    pub(super) async fn kept(self) -> Kept {
        if matches!(self.ended(), Status::Failed) {
            let limited = self.failure.as_ref().is_some_and(|failure| failure["type"] == "usageLimitExceeded");
            // Codex tells only the model why else it failed.
            let text = if limited { "Codex's limit on making images was reached" } else { "" };
            return Kept { output: CallOutput::Words { text: text.into() }, images: Vec::new() };
        }
        match &self.saved_path {
            Some(path) => Kept::of(path, self.revised_prompt).await,
            None => Kept::unkept("Codex didn't say where it saved the image"),
        }
    }
}

impl Kept {
    async fn of(path: &str, prompt: Option<String>) -> Self {
        match image(path).await {
            Ok(kept) => {
                Self { output: CallOutput::Image { image: kept.attachment.clone(), prompt }, images: vec![kept] }
            }
            Err(why) => Self::unkept(&why),
        }
    }

    fn unkept(why: &str) -> Self {
        Self { output: CallOutput::Words { text: format!("The image wasn't kept: {why}") }, images: Vec::new() }
    }
}

/// Codex names the image in full, so a path that isn't is refused rather than read from wherever the adapter runs.
async fn image(path: &str) -> Result<NewAttachment, String> {
    if !Path::new(path).is_absolute() {
        return Err(format!("{path} isn't a full path"));
    }
    let mut bytes = Vec::new();
    let read = async { tokio::fs::File::open(path).await?.take(MAX_BYTES + 1).read_to_end(&mut bytes).await };
    read.await.map_err(|e| format!("couldn't read {path}: {e}"))?;
    let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size_bytes > MAX_BYTES {
        return Err(format!("{path} is bigger than {}", describe_size(MAX_BYTES)));
    }
    // Known by its bytes, as a prompt's file is, rather than by its name.
    let media_type = MediaType::sniff(&bytes);
    if !media_type.is_bitmap() || media_type.check(&bytes).is_err() {
        return Err(format!("{path} isn't an image the model can see"));
    }
    let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
    let attachment = Attachment { id, name: file_name(path), media_type, size_bytes };
    Ok(NewAttachment { attachment, data: AttachmentBytes::new(bytes) })
}
