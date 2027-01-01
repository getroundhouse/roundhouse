use std::sync::Arc;

use client_ui::references::{References, Waiter};
use gpui_kit::base::text::editor_host::RenderContext;
use gpui_kit::component::text::MarkdownExtensions;
use gpui_kit::{ImageSource, SharedUri};
use protocol::event::{LinkedImage, SkippedImage};

use super::{Taken, fences};
use crate::FileLinks;
use crate::linked_images::LinkedImages;

#[derive(Default)]
pub(crate) enum Draws {
    #[default]
    Standard,
    Server,
    ServerChoice,
    Prompt(MarkdownExtensions),
    Document(Extensions),
    Agent(Extensions),
}

pub(crate) struct Extensions {
    pub(crate) plugins: MarkdownExtensions,
    pub(crate) resolver: Box<dyn Fn(&SharedUri) -> ImageSource + Send + Sync>,
}

impl Draws {
    pub(crate) fn prompt<W: Waiter>(references: &References<W>, waiter: W) -> Self {
        Self::Prompt(crate::references::drawing(MarkdownExtensions::default().footnotes_in_place(), references, waiter))
    }

    pub(crate) fn document(linked: &LinkedImages<()>, files: Option<&FileLinks>) -> Self {
        Self::Document(Extensions::new(linked, (), (&[], &[]), files))
    }

    /// The same Markdown draws while the reply streams. Copies of images and reasons for skipping them arrive
    /// with the recorded reply.
    pub(crate) fn agent<W: Waiter>(
        linked: &LinkedImages<W>,
        references: &References<W>,
        waiter: W,
        images: (&[LinkedImage], &[SkippedImage]),
        files: Option<&FileLinks>,
    ) -> Self {
        let mut extensions = Extensions::new(linked, waiter, images, files);
        extensions.plugins = crate::references::drawing(extensions.plugins, references, waiter)
            .plugin(crate::file_links::DrawsFileChips { files: files.cloned() });
        Self::Agent(extensions)
    }

    pub(super) fn taken(&self, file_chips: bool) -> Taken {
        match self {
            Self::Standard | Self::Server | Self::ServerChoice => Taken::Standard,
            Self::Prompt(_) => Taken::Prompt,
            Self::Document(_) => Taken::Document,
            Self::Agent(_) => Taken::Agent { file_chips },
        }
    }

    pub(super) fn apply(self, context: RenderContext) -> RenderContext {
        match self {
            Self::Standard => context,
            // A server can supply any URI, including a path or a local application's command.
            Self::Server | Self::ServerChoice => {
                let mut context = context;
                if matches!(self, Self::ServerChoice) {
                    let style = context.style().clone().with_paragraph_gap(gpui_kit::rems(look::LIST_ITEM_GAP));
                    context = context.with_style(style);
                }
                context.on_link_click(|_, _, _, _| {}).with_image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
            }
            Self::Prompt(plugins) => context.with_markdown_extensions(Arc::new(plugins)),
            Self::Document(extensions) | Self::Agent(extensions) => {
                context.with_image_source(extensions.resolver).with_markdown_extensions(Arc::new(extensions.plugins))
            }
        }
    }
}

impl Extensions {
    fn new<W: Waiter>(
        linked: &LinkedImages<W>,
        waiter: W,
        (kept, skipped): (&[LinkedImage], &[SkippedImage]),
        files: Option<&FileLinks>,
    ) -> Self {
        let images = linked.clone();
        let plugins = fences::drawing(move |fence, window, cx| match fence.renderer {
            fences::Renderer::Mermaid => images.diagram(fence, waiter, window, cx),
        });
        let plugins = linked.drawing(waiter, kept, skipped, files, plugins);
        Self { plugins, resolver: Box::new(linked.resolver(waiter, kept)) }
    }
}
