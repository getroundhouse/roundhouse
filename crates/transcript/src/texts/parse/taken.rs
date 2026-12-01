use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::text::MarkdownExtensions;

use crate::{linked_images, references};

/// Part of how a text is parsed, so a text parsed with one set isn't drawn as another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in super::super) struct Taken {
    pub(in super::super) images: bool,
    pub(in super::super) references: bool,
}

impl Taken {
    pub(in super::super) const NONE: Self = Self { images: false, references: false };

    pub(in super::super) fn of(source: &str, images: bool, references: bool) -> Self {
        Self {
            images: images && linked_images::may_take(source),
            references: references && references::may_link(source),
        }
    }

    pub(super) fn read_with(self, from: usize, seen: HashSet<references::Seen>) -> Arc<MarkdownExtensions> {
        if !self.images && !self.references {
            return Arc::default();
        }
        let mut extensions = if self.images { linked_images::to_read(from) } else { MarkdownExtensions::default() };
        if self.references {
            extensions = references::reading(extensions, from, seen);
        }
        Arc::new(extensions)
    }
}
