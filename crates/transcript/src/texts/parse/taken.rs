//! Which elements of a Markdown text the transcript parses and draws itself rather than leaving to the kit: linked
//! images and diagrams (`crate::linked_images`), and links to GitHub issues and pull requests (`crate::references`).

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::text::MarkdownExtensions;

use crate::{linked_images, references};

/// Which of a text's elements the transcript parses and draws itself, rather than leaving to the kit. Part of how a
/// text is parsed, so a text parsed with one set isn't drawn as another, and one with none to take keeps the parse it
/// got without them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in super::super) struct Taken {
    pub(in super::super) images: bool,
    pub(in super::super) references: bool,
}

impl Taken {
    pub(in super::super) const NONE: Self = Self { images: false, references: false };

    /// Which elements of `source` the transcript parses itself, masked by whether the caller draws images and whether
    /// it draws references. A text with neither to take is parsed the same either way.
    pub(in super::super) fn of(source: &str, images: bool, references: bool) -> Self {
        Self {
            images: images && linked_images::may_take(source),
            references: references && references::may_link(source),
        }
    }

    /// What the kit parses a text with, from byte `from` of it on, with `seen` references already linked before `from`.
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
