use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::text::MarkdownExtensions;

use super::super::fences;
use crate::{linked_images, references};

/// The cache key describes what this text can draw. The first fence, image or link arriving late in a reply
/// doesn't change the key and force the whole reply to be parsed again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Taken {
    Standard,
    Prompt,
    Document,
    Agent { file_chips: bool },
}

impl Taken {
    pub(super) fn read_with(
        self,
        source: &str,
        from: usize,
        seen: HashSet<references::Seen>,
    ) -> Arc<MarkdownExtensions> {
        // Each block of a document is drawn from its own parse, so a footnote is drawn where it's written.
        let mut extensions = MarkdownExtensions::default().footnotes_in_place();
        if self == Self::Prompt {
            return Arc::new(references::local_links(extensions, from));
        }
        if self != Self::Standard {
            extensions = fences::reading(extensions, from);
            if source.contains("![") {
                extensions = linked_images::to_read(extensions, from);
            }
        }
        if let Self::Agent { file_chips } = self {
            if references::may_link(source) {
                extensions = references::reading(extensions, from, seen);
            }
            if file_chips && source.contains(']') {
                extensions = extensions.plugin(crate::file_links::ReadsFileChips { from });
            }
        }
        Arc::new(extensions)
    }
}
