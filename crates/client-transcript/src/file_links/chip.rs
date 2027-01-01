use ::transcript::markdown::{Chip, Label};
use client_ui::FilePlace;
use gpui_kit::base::text::editor_host::InlineNode;
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, TestSupportExt as _, Window, div,
};
use look::{RightClickMenu as _, Tooltipped as _, Typeset as _};

use super::address::{Address, FileLink};
use super::opening::FileLinks;

pub(crate) struct FileChip {
    file: FileLink,
    pub(crate) at: usize,
    pub(crate) label: Option<Label>,
}

pub(crate) struct DrawsFileChips {
    pub(crate) files: Option<FileLinks>,
}

pub(crate) struct ReadsFileChips {
    pub(crate) from: usize,
}

const NAME: &str = "worktree-file-link";

pub(crate) fn is_chip(node: &InlineNode) -> bool {
    node.as_custom().is_some_and(|custom| custom.name() == NAME)
}

impl MarkdownPlugin for ReadsFileChips {
    fn name(&self) -> &str {
        NAME
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Address::File(file) = Address::read(cx.link_destination(node)?) else { return None };
        // A linked picture keeps its picture.
        if holds_picture(node) {
            return None;
        }
        let Chip { words, label } = Chip::new(cx.source(), node, &file.path);
        let at = self.from + cx.offset() + node.position()?.start.offset;
        Some(MarkdownNode::new(NAME, FileChip { file, at, label }).text(words))
    }
}

impl MarkdownPlugin for DrawsFileChips {
    fn name(&self) -> &str {
        NAME
    }

    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        _: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let FileChip { file, at, .. } = node.data::<FileChip>()?;
        let size = look::ChipSize::Small;
        // Only a path that ends in a slash says it's a folder before it's opened.
        let kind = if file.path.ends_with('/') { look::ChipKind::Folder } else { look::ChipKind::File };
        let chip = look::chip(kind, size, file.path.clone()).label(node.as_text().to_string());
        let target = match &file.lines {
            Some(lines) if lines.start() != lines.end() => format!("{}:{}-{}", file.path, lines.start(), lines.end()),
            Some(lines) => format!("{}:{}", file.path, lines.start()),
            None => file.path.clone(),
        };
        let id = ElementId::NamedInteger(format!("file-link/{}", file.path).into(), u64::try_from(*at).ok()?);
        let chip = div().id(id).apart_from_its_text().child(chip).says(target, window).test_support();
        let chip = match self.files.as_ref().and_then(|files| files.menu_of(file.clone(), FilePlace::Chip)) {
            Some(menu) => chip.right_click_menu(menu, window).into_any_element(),
            None => chip.into_any_element(),
        };
        Some(InlineElement::new(chip).with_baseline(size.baseline(window, cx)))
    }
}

fn holds_picture(node: &Node) -> bool {
    matches!(node, Node::Image(_) | Node::ImageReference(_))
        || node.children().is_some_and(|children| children.iter().any(holds_picture))
}
