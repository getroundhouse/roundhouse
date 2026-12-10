use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::text::MarkdownExtensions;

use crate::{linked_images, references};

/// Part of how a text is parsed, so a text parsed with one set isn't drawn as another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in super::super) struct Taken {
    pub(in super::super) images: bool,
    pub(in super::super) file_chips: bool,
    pub(in super::super) references: bool,
}

impl Taken {
    pub(in super::super) const NONE: Self = Self { images: false, references: false, file_chips: false };

    pub(in super::super) fn of(source: &str, images: bool, references: bool, file_chips: bool) -> Self {
        Self {
            file_chips: file_chips && source.contains(']'),
            images: images && linked_images::may_take(source),
            references: references && references::may_link(source),
        }
    }

    pub(super) fn read_with(self, from: usize, seen: HashSet<references::Seen>) -> Arc<MarkdownExtensions> {
        let extensions = if self.images { linked_images::to_read(from) } else { MarkdownExtensions::default() };
        // Each block of a text is drawn from its own parse, so a footnote is drawn where it's written, rather than
        // gathered at the end of a parse.
        let mut extensions = extensions.footnotes_in_place();
        if self.references {
            extensions = references::reading(extensions, from, seen);
        }
        if self.file_chips {
            extensions = extensions.plugin(crate::file_links::ReadsFileChips { from });
        }
        Arc::new(extensions)
    }
}
