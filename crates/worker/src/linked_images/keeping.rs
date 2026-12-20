use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use protocol::attachment::{MAX_BYTES_PER_FRAME, NewAttachment};
use protocol::event::{ContentBlock, EventBody, LinkedImage, SkippedImage};
use tokio::task::JoinHandle;

// A drive can take a few seconds to wake, but the chat's next event and even its exit wait behind this one.
const KEEP_WITHIN: Duration = Duration::from_secs(10);

pub(crate) async fn keep_in(worktree: &Path, body: EventBody) -> (EventBody, Vec<NewAttachment>) {
    let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = &body else {
        return (body, Vec::new());
    };
    if !blocks.iter().any(|block| matches!(block, ContentBlock::Text { text, .. } if LinkedImage::might_have(text))) {
        return (body, Vec::new());
    }
    let (worktree, mut copy) = (worktree.to_path_buf(), body.clone());
    let keeping = tokio::task::spawn_blocking(move || {
        let kept = keep(&worktree, &mut copy, MAX_BYTES_PER_FRAME);
        (copy, kept)
    });
    finish(body, keeping).await
}

pub(super) async fn finish(
    mut original: EventBody,
    keeping: JoinHandle<(EventBody, Vec<NewAttachment>)>,
) -> (EventBody, Vec<NewAttachment>) {
    match tokio::time::timeout(KEEP_WITHIN, keeping).await {
        Ok(Ok(done)) => return done,
        Ok(Err(_)) => {} // A panic still leaves the original event.
        Err(_) => {
            // An in-flight disk read can outlive the deadline. Only the untouched event goes to the hub.
            record(&mut original, |path| {
                let name = Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or(path);
                let seconds = KEEP_WITHIN.as_secs();
                Some(Err(format!("{name} was skipped after {seconds} seconds waiting for media")))
            });
        }
    }
    (original, Vec::new())
}

/// Only the agent's reply can name a file outside the worktree. A tool's input or output cannot.
pub(super) fn keep(worktree: &Path, body: &mut EventBody, mut left: u64) -> Vec<NewAttachment> {
    let reply = matches!(body, EventBody::Assistant { .. });
    record(body, |path| {
        if reply {
            Some(crate::images::in_reply(worktree, path, &mut left))
        } else {
            crate::images::attachment(worktree, path, &mut left).map(Ok)
        }
    })
}

/// Each text names the copies it uses, but the event carries the bytes just once.
fn record(
    body: &mut EventBody,
    mut read: impl FnMut(&str) -> Option<Result<NewAttachment, String>>,
) -> Vec<NewAttachment> {
    let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = body else {
        return Vec::new();
    };
    let mut seen = HashMap::new();
    let mut kept = Vec::new();
    for block in blocks {
        let ContentBlock::Text { text, images, skipped_images } = block else { continue };
        for address in LinkedImage::addresses(text) {
            let entry = seen.entry(address.clone()).or_insert_with(|| {
                let path = LinkedImage::path(&address)?;
                Some(read(&path)?.map(|image| {
                    let attachment = image.attachment.clone();
                    kept.push(image);
                    attachment
                }))
            });
            match entry {
                Some(Ok(attachment)) => images.push(LinkedImage { address, attachment: attachment.clone() }),
                Some(Err(message)) => skipped_images.push(SkippedImage { address, message: message.clone() }),
                None => {}
            }
        }
    }
    kept
}
