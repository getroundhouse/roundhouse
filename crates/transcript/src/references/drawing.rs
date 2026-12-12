use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, TestSupportExt as _,
    Window, div,
};
use look::{ChipKind, GithubState, IssueState, PullRequestState, RightClickMenu as _, Typeset as _};
use protocol::model::{Phase, ReferenceSaid};

use super::card::{card, menu};
use super::kept::References;
use super::reading::{Named, REFERENCE};
use crate::linked_images::Waiter;

/// A chip among a paragraph's words is a small one, shorter than their line.
const SIZE: look::ChipSize = look::ChipSize::Small;

pub(crate) fn drawing<W: Waiter>(
    extensions: MarkdownExtensions,
    references: &References<W>,
    drawer: W,
) -> MarkdownExtensions {
    extensions.plugin(DrawsReferences { references: references.clone(), drawer })
}

struct DrawsReferences<W> {
    references: References<W>,
    drawer: W,
}

impl<W: Waiter> MarkdownPlugin for DrawsReferences<W> {
    fn name(&self) -> &str {
        REFERENCE
    }

    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }

    /// Draws a mention as a chip where it can. Otherwise the kit draws the link as it was written.
    fn render_inline(
        &self,
        node: &MarkdownNode,
        _: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let named = node.data::<Named>()?.clone();
        let said = self.references.read(&named.ask, self.drawer, cx)?;
        let chip = chip(&named, said, self.references.clone(), window)?;
        // It's drawn as the link, among the words around it, whose underline, and any bold, italics or line through
        // them, the chip, its card and its menu would take.
        let chip = div().apart_from_its_text().child(chip);
        Some(InlineElement::new(chip).with_baseline(SIZE.baseline(window, cx)))
    }
}

/// `None` for what this version can't draw.
fn chip<W: Waiter>(
    named: &Named,
    reference: ReferenceSaid,
    references: References<W>,
    window: &Window,
) -> Option<gpui_kit::AnyElement> {
    let (kind, state) = kind_and_state(&reference)?;
    let title = reference.about()?.title.clone();
    let label = references.label(&named.ask);
    let chip = look::chip(kind, SIZE, label.clone()).state(state).when(named.first, |chip| chip.title(title));
    // The first mention, which is the one a text titles, is known by only its label, and a later one by where it
    // is, too, so none share an element.
    let id = |what: &str| {
        let name = if named.first { format!("{what}/{label}") } else { format!("{what}/{label}/{}", named.at) };
        ElementId::Name(name.into())
    };
    let (for_menu, for_card, menu_references) = (reference.clone(), reference, references.clone());
    // A click opens the link it's the words of, as the kit opens any link, to where the link goes, such as a comment.
    let menu = move |list, _: &mut Window, cx: &mut App| {
        let tie = menu_references.tie(&for_menu);
        menu(&for_menu, &tie, &menu_references, list, cx)
    };
    let chip = div().id(id("reference")).flex_none().child(chip).test_support().right_click_menu(menu, window);
    Some(
        look::hover_card_with_a_button(id("reference-card"))
            .anchor(Anchor::TopLeft)
            .trigger(chip)
            .content(move |_, window, cx| {
                let tie = references.tie(&for_card);
                card(&for_card, state, &tie, &references, window, cx)
            })
            .into_any_element(),
    )
}

/// `None` for a kind or a state this version doesn't know, which is drawn as it was written.
pub(crate) fn kind_and_state(reference: &ReferenceSaid) -> Option<(ChipKind, GithubState)> {
    use protocol::model::IssueState as Issue;
    match reference {
        ReferenceSaid::Issue(issue) => {
            let state = match issue.summary.state {
                Issue::Open => IssueState::Open,
                Issue::Done => IssueState::Done,
                Issue::NotPlanned => IssueState::NotPlanned,
                Issue::Unknown => return None,
            };
            Some((ChipKind::Issue, state.into()))
        }
        ReferenceSaid::PullRequest(pull_request) => {
            Some((ChipKind::PullRequest, pull_request_state(pull_request.summary.phase())?.into()))
        }
        ReferenceSaid::Missing | ReferenceSaid::Unknown => None,
    }
}

/// `None` for a phase this version doesn't know.
pub(crate) fn pull_request_state(phase: Phase) -> Option<PullRequestState> {
    Some(match phase {
        Phase::Open => PullRequestState::Open,
        Phase::Draft => PullRequestState::Draft,
        Phase::Queued(_) => PullRequestState::Queued,
        Phase::Merged => PullRequestState::Merged,
        Phase::Closed => PullRequestState::Closed,
        Phase::Unknown => return None,
    })
}
