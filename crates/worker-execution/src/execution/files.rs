use std::collections::HashMap;

use protocol::attachment::{AttachmentBytes, NewAttachment};
use protocol::model::AttachmentId;
use protocol::worker::executions::FilePart;
use tracing::warn;

/// Enough for a few videos while the hub is away.
const KEPT: usize = 256 << 20;

/// The files that events in the stream name, until the hub has recorded those events.
#[derive(Default)]
pub(super) struct Files {
    kept: HashMap<AttachmentId, Kept>,
    bytes: usize,
}

struct Kept {
    data: AttachmentBytes,
    named_at: u64,
}

impl Files {
    /// The event still names one there's no room for, and the hub records that event without it.
    pub(super) fn keep(&mut self, files: Vec<NewAttachment>, named_at: u64) {
        for NewAttachment { attachment, data } in files {
            let size = data.as_slice().len();
            if let Some(held) = self.kept.get_mut(&attachment.id) {
                held.named_at = named_at;
            } else if self.bytes.saturating_add(size) > KEPT {
                warn!(name: "execution.file_unkept", file = %attachment.id, size, "Too many files are waiting for the hub");
            } else {
                self.kept.insert(attachment.id, Kept { data, named_at });
                self.bytes += size;
            }
        }
    }

    pub(super) fn recorded(&mut self, through: u64) {
        self.kept.retain(|_, kept| kept.named_at > through);
        self.bytes = self.kept.values().map(|kept| kept.data.as_slice().len()).sum();
    }

    pub(super) fn part(&self, file: &AttachmentId, from: u64) -> FilePart {
        let Some(kept) = self.kept.get(file) else { return FilePart::Gone };
        let from = usize::try_from(from).unwrap_or(usize::MAX);
        let rest = kept.data.as_slice().get(from..).unwrap_or_default();
        FilePart::Bytes(rest[..rest.len().min(FilePart::MAX)].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::image;

    use super::*;

    #[test]
    fn a_file_stays_until_the_hub_has_recorded_the_event_that_names_it() {
        let mut files = Files::default();
        let new = |id| NewAttachment { attachment: image(id), data: AttachmentBytes::new(vec![1]) };
        files.keep(vec![new("a"), new("b")], 5);
        files.keep(vec![new("b")], 6);
        assert_eq!(files.bytes, 2);

        files.recorded(4);
        assert!(files.part(&"a".into(), 0) == FilePart::Bytes(vec![1]));
        assert!(files.part(&"a".into(), 1) == FilePart::Bytes(Vec::new()), "its end");
        files.recorded(5);
        assert!(files.part(&"a".into(), 0) == FilePart::Gone);
        assert!(files.part(&"b".into(), 0) == FilePart::Bytes(vec![1]), "another event names it");
        files.recorded(6);
        assert_eq!(files.bytes, 0);
    }
}
