use std::collections::HashMap;
use std::path::Path;

use protocol::attachment::{Attachment, MAX_BYTES_PER_FRAME, NewAttachment};
use protocol::event::{ContentBlock, EventBody, LinkedImage};

pub(crate) async fn keep_in(worktree: &Path, body: EventBody) -> (EventBody, Vec<NewAttachment>) {
    if !texts(&body).any(LinkedImage::might_have) {
        return (body, Vec::new());
    }
    let (worktree, unchanged) = (worktree.to_path_buf(), body.clone());
    let keeping = tokio::task::spawn_blocking(move || {
        let mut body = body;
        let kept = keep(&worktree, &mut body, MAX_BYTES_PER_FRAME);
        (body, kept)
    });
    // Only a panic ends it early, and the event still goes, without its images.
    keeping.await.unwrap_or((unchanged, Vec::new()))
}

/// One that isn't there, isn't an image inside the worktree, or is past the `left` bytes the event can carry, is left
/// out.
pub(super) fn keep(worktree: &Path, body: &mut EventBody, left: u64) -> Vec<NewAttachment> {
    let mut reading = Reading::new(worktree, left);
    for (text, images) in texts_mut(body) {
        images.extend(reading.images_in(text));
    }
    reading.kept
}

struct Reading<'a> {
    worktree: &'a Path,
    left: u64,
    read: HashMap<String, Option<Attachment>>,
    kept: Vec<NewAttachment>,
}

impl<'a> Reading<'a> {
    fn new(worktree: &'a Path, left: u64) -> Self {
        Self { worktree, left, read: HashMap::new(), kept: Vec::new() }
    }

    /// Each image `text` points to, in order, once for each place it does, reading any not read yet.
    fn images_in(&mut self, text: &str) -> Vec<LinkedImage> {
        let mut images = Vec::new();
        for address in LinkedImage::addresses(text) {
            let attachment = self.read.entry(address.clone()).or_insert_with(|| {
                let path = LinkedImage::path(&address)?;
                let image = crate::images::attachment(self.worktree, &path, &mut self.left)?;
                let attachment = image.attachment.clone();
                self.kept.push(image);
                Some(attachment)
            });
            if let Some(attachment) = attachment {
                images.push(LinkedImage { address, attachment: attachment.clone() });
            }
        }
        images
    }
}

fn texts(body: &EventBody) -> impl Iterator<Item = &str> {
    let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = body else {
        return [].iter().filter_map(text_of);
    };
    blocks.iter().filter_map(text_of)
}

fn text_of(block: &ContentBlock) -> Option<&str> {
    match block {
        ContentBlock::Text { text, .. } => Some(text),
        ContentBlock::Thinking { .. }
        | ContentBlock::Image { .. }
        | ContentBlock::Call { .. }
        | ContentBlock::CallResult { .. }
        | ContentBlock::Unknown => None,
    }
}

fn texts_mut(body: &mut EventBody) -> impl Iterator<Item = (&str, &mut Vec<LinkedImage>)> {
    let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = body else {
        return [].iter_mut().filter_map(text_and_images);
    };
    blocks.iter_mut().filter_map(text_and_images)
}

fn text_and_images(block: &mut ContentBlock) -> Option<(&str, &mut Vec<LinkedImage>)> {
    match block {
        ContentBlock::Text { text, images } => Some((text.as_str(), images)),
        ContentBlock::Thinking { .. }
        | ContentBlock::Image { .. }
        | ContentBlock::Call { .. }
        | ContentBlock::CallResult { .. }
        | ContentBlock::Unknown => None,
    }
}
