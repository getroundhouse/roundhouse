use super::super::LinkedImages;
use super::super::loading::Waiter;
use super::diagrams::DIAGRAM;
use crate::images_that_open::{self, Decoded};
use crate::videos::{VideoPlayer, expand};
use gpui_kit::component::h_flex;
use gpui_kit::component::text::markdown_ast::{Delete, Emphasis, Image, Link, LinkReference, Node, Strong};
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{Hand as _, pixels};
use parking_lot::Mutex;
use protocol::event::LinkedImage;
use std::collections::HashSet;
use std::sync::Arc;

/// The names the kit knows each kind of node by.
pub(super) const ALONE: &str = "linked-image-alone";
pub(super) const AMONG_WORDS: &str = "linked-image-among-words";

/// What the kit's `inline_image_size_for_line` leaves for one.
const AMONG_WORDS_SHARE: f32 = 0.75;

/// Whether `source` may hold an image, which starts `![`, or a diagram, whose block says `mermaid`. One with neither is
/// parsed the same with these extensions as without them.
pub(crate) fn may_take(source: &str) -> bool {
    let language = crate::diagrams::LANGUAGE.as_bytes();
    source.contains("![") || source.as_bytes().windows(language.len()).any(|word| word.eq_ignore_ascii_case(language))
}

/// Made for each parse, since what reads a paragraph and what reads its images share what's noted of that one.
pub(crate) fn to_read(from: usize) -> MarkdownExtensions {
    let reading = Arc::new(Reading { from, among_words: Mutex::default() });
    let paragraphs = Arc::clone(&reading);
    MarkdownExtensions::default()
        .block_parser(move |node: &Node, cx: &MarkdownParseContext<'_>| {
            paragraphs.paragraph(node, cx).or_else(|| paragraphs.diagram(node, cx))
        })
        .plugin(ReadsAmongWords(reading))
}

#[cfg(test)]
pub(crate) fn taken_at(node: &MarkdownNode) -> Option<usize> {
    node.data::<Pointed>().map(|image| image.at)
}

pub(in super::super) fn to_draw<W: Waiter>(
    linked: &LinkedImages<W>,
    waiter: W,
    kept: &[LinkedImage],
    extensions: MarkdownExtensions,
) -> MarkdownExtensions {
    let lookup = Lookup { linked: linked.clone(), waiter, kept: kept.into() };
    let (alone, diagrams) = (lookup.clone(), linked.clone());
    extensions
        .block_renderer(ALONE, move |node: &MarkdownNode, _: &mut Window, cx: &mut App| alone.alone(node, cx))
        .block_renderer(DIAGRAM, move |node: &MarkdownNode, window: &mut Window, cx: &mut App| {
            diagrams.diagram(node, waiter, window, cx)
        })
        .plugin(DrawsAmongWords(lookup))
}

pub(super) struct Reading {
    pub(super) from: usize,
    /// Noted as a paragraph is read, which relies on the kit offering a paragraph before anything in it. If it didn't,
    /// none would be noted, and each image would be left to the kit, which opens nothing.
    pub(super) among_words: Mutex<HashSet<usize>>,
}

/// Where it starts in the text names the image's element, since no other image in the text shares it.
pub(super) struct Pointed {
    pub(super) address: String,
    pub(super) at: usize,
}

impl Pointed {
    pub(super) fn element(&self) -> ElementId {
        ElementId::Name(format!("linked-image/{}", self.at).into())
    }
}

impl Reading {
    pub(super) fn paragraph(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Paragraph(paragraph) = node else { return None };
        match Holds::of(&paragraph.children) {
            Holds::OnlyAnImage(image) => Some(MarkdownNode::new(ALONE, self.pointed(image, cx)?)),
            Holds::Words(images) => {
                self.among_words.lock().extend(images.into_iter().filter_map(|image| self.starts_at(image, cx)));
                None
            }
            Holds::TheKits => None,
        }
    }

    pub(super) fn among_words(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Image(image) = node else { return None };
        let pointed = self.pointed(image, cx).filter(|pointed| self.among_words.lock().contains(&pointed.at))?;
        // What the kit draws in its place if it can't set it on the line, and what it's called to assistive apps.
        // The kit takes the image's Markdown for one that says nothing.
        let says = if image.alt.trim().is_empty() { " " } else { image.alt.as_str() };
        Some(MarkdownNode::new(AMONG_WORDS, pointed).text(says.to_string()))
    }

    pub(super) fn pointed(&self, image: &Image, cx: &MarkdownParseContext<'_>) -> Option<Pointed> {
        Some(Pointed { address: image.url.clone(), at: self.starts_at(image, cx)? })
    }

    pub(super) fn starts_at(&self, image: &Image, cx: &MarkdownParseContext<'_>) -> Option<usize> {
        Some(self.from + cx.offset() + image.position.as_ref()?.start.offset)
    }
}

/// The kit takes what reads something in a line and what draws it only together, as a plugin, where it takes a
/// block's apart. So an image among words has a plugin to read it and one to draw it, known by the same name, and
/// neither does the other's half.
struct ReadsAmongWords(pub(super) Arc<Reading>);

impl MarkdownPlugin for ReadsAmongWords {
    fn name(&self) -> &str {
        AMONG_WORDS
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        self.0.among_words(node, cx)
    }
}

struct DrawsAmongWords<W>(pub(super) Lookup<W>);

impl<W: Waiter> MarkdownPlugin for DrawsAmongWords<W> {
    fn name(&self) -> &str {
        AMONG_WORDS
    }

    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let image = node.data::<Pointed>()?;
        let height = context.line_height() * AMONG_WORDS_SHARE;
        // Left to the kit, something that isn't its own image sits on the bottom of the text.
        let text = context.text_style().to_run(1);
        let text = window.text_system().shape_line(" ".into(), context.font_size(), &[text], None);
        let baseline = in_the_middle(height, text.ascent, text.descent);
        Some(InlineElement::new(self.0.among_words(image, height, cx)).with_baseline(baseline))
    }
}

#[derive(Clone)]
struct Lookup<W> {
    pub(super) linked: LinkedImages<W>,
    pub(super) waiter: W,
    pub(super) kept: Arc<[LinkedImage]>,
}

impl<W: Waiter> Lookup<W> {
    pub(super) fn alone(&self, node: &MarkdownNode, cx: &mut App) -> AnyElement {
        let drawn = node.data::<Pointed>().and_then(|image| {
            let (ready, covers) = self.ready(image, cx)?;
            Some(match self.player(image) {
                // In a row, as an image is, so it's no taller than its own shape.
                Some(player) => h_flex().id(image.element()).w_full().child(player).test_support().into_any_element(),
                None => images_that_open::whole(div().id(image.element()), ready, covers),
            })
        });
        // Nothing while it loads, or if it can't be shown, as the kit draws one.
        drawn.unwrap_or_else(|| div().into_any_element())
    }

    /// A video among words is its still, which a click opens over the window, to play there.
    pub(super) fn among_words(&self, image: &Pointed, height: Pixels, cx: &mut App) -> AnyElement {
        let Some((ready, covers)) = self.ready(image, cx) else { return div().size(height).into_any_element() };
        let frame = div().id(image.element());
        let frame = match self.player(image) {
            Some(player) => frame.hand().on_click(move |_: &ClickEvent, window, cx| expand(player.clone(), window, cx)),
            None => images_that_open::opening(frame, ready.clone(), covers),
        };
        frame
            .w(height * (pixels(covers.0) / pixels(covers.1)))
            .h(height)
            .child(images_that_open::picture(&ready.into()).size_full())
            .test_support()
            .into_any_element()
    }

    fn player(&self, image: &Pointed) -> Option<Entity<VideoPlayer>> {
        self.linked.player(&image.address, &self.kept)
    }

    /// Starts it loading the first time it's asked for.
    pub(super) fn ready(&self, image: &Pointed, cx: &mut App) -> Option<(Decoded, (u32, u32))> {
        self.linked.ready(&image.address, &self.kept, self.waiter, cx)
    }
}

/// Bold, italics and struck text are looked past, as the kit does for a standalone image, so `**![The
/// board](board.png)**` is an image alone.
pub(super) enum Holds<'a> {
    OnlyAnImage(&'a Image),
    /// One in a link isn't among them.
    Words(Vec<&'a Image>),
    /// Several images and no words, which `crate::images_apart` doesn't set apart, any that's a link or refers to its
    /// address, and any beside a tag of HTML, which only the kit can say the words of.
    TheKits,
}

#[derive(Default)]
struct Inside<'a> {
    pub(super) images: Vec<&'a Image>,
    pub(super) words: bool,
    /// An image in a link or one that refers to its address, which the kit draws, or a tag of HTML.
    pub(super) the_kits: bool,
}

impl<'a> Holds<'a> {
    pub(super) fn of(children: &'a [Node]) -> Self {
        let mut inside = Inside::default();
        inside.read(children, false);
        match inside {
            Inside { images, words: true, .. } => Self::Words(images),
            Inside { images, the_kits: false, .. } if images.len() == 1 => Self::OnlyAnImage(images[0]),
            Inside { .. } => Self::TheKits,
        }
    }
}

impl<'a> Inside<'a> {
    pub(super) fn read(&mut self, children: &'a [Node], in_a_link: bool) {
        for child in children {
            if let Node::Emphasis(Emphasis { children, .. })
            | Node::Strong(Strong { children, .. })
            | Node::Delete(Delete { children, .. }) = child
            {
                self.read(children, in_a_link);
            } else if let Node::Link(Link { children, .. }) | Node::LinkReference(LinkReference { children, .. }) =
                child
            {
                self.read(children, true);
            } else if let (Node::Image(image), false) = (child, in_a_link) {
                self.images.push(image);
            } else if matches!(child, Node::Image(_) | Node::ImageReference(_) | Node::Html(_)) {
                self.the_kits = true;
            } else {
                self.words = true;
            }
        }
    }
}

/// Where the kit's `inline_flow` sets an image. Each platform's text system gives a descent as a size, and the one
/// headless tests draw with gives it below zero, so it's read as a size either way. With a baseline outside it, the kit
/// would draw what the element says in its place.
pub(super) fn in_the_middle(height: Pixels, ascent: Pixels, descent: Pixels) -> Pixels {
    ((height + ascent - descent.abs()) / 2.).clamp(px(0.), height)
}
