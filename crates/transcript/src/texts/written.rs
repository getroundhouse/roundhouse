use client_ui::references::{References, Waiter};
use gpui_kit::base::text::editor_host::FlowPosition;
use gpui_kit::component::text::MarkdownExtensions;
use gpui_kit::{ElementId, ImageSource, SharedUri};
use protocol::event::LinkedImage;

use super::{Marked, Place, Style, TextAt};
use crate::find::{FindLook, TextId, view_id};
use crate::linked_images::LinkedImages;

pub(super) type ImageResolver = Box<dyn Fn(&SharedUri) -> ImageSource + Send + Sync>;

#[derive(Default)]
pub(crate) struct Draws {
    pub(super) plugins: MarkdownExtensions,
    pub(super) resolver: Option<ImageResolver>,
    pub(super) images: bool,
    pub(super) chips: bool,
}

impl Draws {
    pub(crate) fn images<W: Waiter>(mut self, linked: &LinkedImages<W>, waiter: W, kept: &[LinkedImage]) -> Self {
        self.plugins = linked.drawing(waiter, kept, self.plugins);
        self.resolver = Some(Box::new(linked.resolver(waiter, kept)));
        self.images = true;
        self
    }

    pub(crate) fn chips<W: Waiter>(mut self, references: &References<W>, drawer: W) -> Self {
        self.plugins =
            crate::references::drawing(self.plugins, references, drawer).plugin(crate::file_links::DrawsFileChips);
        self.chips = true;
        self
    }
}

pub(crate) struct Written<'a> {
    pub(crate) at: Place,
    pub(crate) element: ElementId,
    pub(crate) found: Option<(&'a TextId, &'a FindLook)>,
    pub(crate) text: &'a str,
    pub(crate) area: Option<ElementId>,
    pub(crate) style: Style,
    /// Where it sits among blocks, which decides the gaps the kit leaves around it, as among a document's blocks.
    pub(crate) flow: Option<FlowPosition>,
    /// `None` unless what's after them is only read, as the definitions a document's block refers to are.
    pub(crate) shown: Option<usize>,
    pub(crate) dimmed_from: Option<usize>,
    pub(crate) marked: Option<Marked>,
}

impl<'a> Written<'a> {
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

    pub(crate) fn block_of_a_text(mut self, flow: Option<FlowPosition>, shown: usize) -> Self {
        (self.flow, self.shown) = (flow, Some(shown));
        self
    }

    pub(crate) fn marked(mut self, marked: Marked) -> Self {
        self.marked = Some(marked);
        self
    }

    /// Puts it in the scrolling `area`, which scrolls on under a drag that starts in it.
    pub(crate) fn in_area(mut self, area: ElementId) -> Self {
        self.area = Some(area);
        self
    }
}
