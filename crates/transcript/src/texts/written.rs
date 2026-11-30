//! One of the chat's Markdown texts as it's to be drawn, which [`Texts::draw`](super::Texts::draw) is given.

use gpui_kit::base::text::editor_host::FlowPosition;
use gpui_kit::component::text::MarkdownExtensions;
use gpui_kit::{ElementId, ImageSource, SharedUri};
use protocol::event::LinkedImage;

use super::{Marked, Place, Style, TextAt};
use crate::find::{FindLook, TextId, view_id};
use crate::linked_images::{LinkedImages, Waiter};
use crate::references::References;

/// Resolves image addresses in a Markdown text to GPUI image sources.
pub(super) type ImageResolver = Box<dyn Fn(&SharedUri) -> ImageSource + Send + Sync>;

/// What the transcript draws itself in a Markdown text instead of leaving to the kit: images and diagrams the hub kept,
/// GitHub reference chips, or both.
#[derive(Default)]
pub(crate) struct Draws {
    pub(super) plugins: MarkdownExtensions,
    pub(super) resolver: Option<ImageResolver>,
    pub(super) images: bool,
    pub(super) references: bool,
}

impl Draws {
    /// Draws the images and diagrams this text points to, using `kept` from the hub, telling `waiter` when one loads.
    pub(crate) fn images<W: Waiter>(mut self, linked: &LinkedImages<W>, waiter: W, kept: &[LinkedImage]) -> Self {
        self.plugins = linked.drawing(waiter, kept, self.plugins);
        self.resolver = Some(Box::new(linked.resolver(waiter, kept)));
        self.images = true;
        self
    }

    /// Draws links to GitHub issues and pull requests as chips, telling `drawer` when what's known of one changes.
    pub(crate) fn references<W: Waiter>(mut self, references: &References<W>, drawer: W) -> Self {
        self.plugins = crate::references::drawing(self.plugins, references, drawer);
        self.references = true;
        self
    }
}

/// One of the chat's Markdown texts, recorded or not yet: where it is in the chat, what its element is known by
/// from one frame to the next, what find knows it by and how what it finds is drawn, if find looks in it, what it says,
/// and the area that scrolls it, if it's in one.
pub(crate) struct Written<'a> {
    pub(crate) at: Place,
    pub(crate) element: ElementId,
    pub(crate) found: Option<(&'a TextId, &'a FindLook)>,
    pub(crate) text: &'a str,
    pub(crate) area: Option<ElementId>,
    pub(crate) style: Style,
    /// Where it stands among the blocks of a text it's one of, which decides the gaps the kit leaves around it, if it
    /// is one, as a document's are.
    pub(crate) flow: Option<FlowPosition>,
    /// How many of its bytes are its own, which it draws, if what's after them is only read, as the definitions a
    /// document's block refers to are.
    pub(crate) shown: Option<usize>,
    /// The byte from which it's drawn dimmed, if it is, as what of a reply read out loud wasn't heard.
    pub(crate) dimmed_from: Option<usize>,
    /// What else it's drawn marked with, if anything.
    pub(crate) marked: Option<Marked>,
}

impl<'a> Written<'a> {
    /// A text find looks in, which it knows as `id`, with what it finds drawn as `find` says.
    pub(crate) fn found(at: impl Into<Place>, id: &'a TextId, find: &'a FindLook, text: &'a str) -> Self {
        Self {
            at: at.into(),
            element: view_id(id),
            found: Some((id, find)),
            text,
            area: None,
            style: Style::for_part(id.1),
            flow: None,
            shown: None,
            dimmed_from: None,
            marked: None,
        }
    }

    /// A text find doesn't look in, such as a plan, whose element is known as `element`.
    pub(crate) fn unfound(at: TextAt, element: ElementId, text: &'a str) -> Self {
        Self {
            at: Place::At(at),
            element,
            found: None,
            text,
            area: None,
            style: Style::Markdown,
            flow: None,
            shown: None,
            dimmed_from: None,
            marked: None,
        }
    }

    /// One block of a text, standing where `flow` says among the others, whose own text is its first `shown` bytes.
    pub(crate) fn block_of_a_text(mut self, flow: Option<FlowPosition>, shown: usize) -> Self {
        (self.flow, self.shown) = (flow, Some(shown));
        self
    }

    /// Marked with `marked`, as well as what's selected and found.
    pub(crate) fn marked(mut self, marked: Marked) -> Self {
        self.marked = Some(marked);
        self
    }

    /// In the area `area`, which scrolls it, and scrolls on under a drag that starts in it.
    pub(crate) fn in_area(mut self, area: ElementId) -> Self {
        self.area = Some(area);
        self
    }
}
