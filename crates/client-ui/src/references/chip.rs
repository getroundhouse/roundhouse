//! The chip an issue or a pull request is drawn as, with its card while the pointer rests on it and its menu on a right
//! click, wherever it's named: in a reply's text, by a link to it, and on a line or in a chat's queue, by a pull
//! request's number.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ChipKind, ChipSize, GithubState, Hand as _, IssueState, PullRequestState, RightClickMenu as _};
use protocol::model::{Phase, PullRequestNumber, ReferenceSaid};

use super::Waiter;
use super::card::{card, menu};
use super::kept::References;

/// One the hub has said what it is. Tests find it as `reference/{name}`.
#[derive(IntoElement)]
#[must_use]
pub struct ReferenceChip<W: Waiter> {
    name: String,
    chip: look::Chip,
    reference: ReferenceSaid,
    state: GithubState,
    references: References<W>,
    opens: bool,
    on_a_line: bool,
}

impl<W: Waiter> ReferenceChip<W> {
    /// `None` for what this version can't draw. `name` is what its IDs are made of, so none is another's where they're
    /// drawn together.
    pub fn of(
        name: impl Into<String>,
        size: ChipSize,
        label: impl Into<SharedString>,
        reference: ReferenceSaid,
        references: References<W>,
    ) -> Option<Self> {
        let (kind, state) = kind_and_state(&reference)?;
        let chip = look::chip(kind, size, label).state(state);
        Some(Self { name: name.into(), chip, reference, state, references, opens: false, on_a_line: false })
    }

    /// Shows its title after its label, as a text's first mention of it does.
    pub fn titled(mut self) -> Self {
        if let Some(about) = self.reference.about() {
            self.chip = self.chip.title(about.title.clone());
        }
        self
    }

    /// Opens it on GitHub when it's clicked, where it isn't the words of a link that would.
    fn opens(mut self) -> Self {
        self.opens = true;
        self
    }

    /// As a line has it, which shows what pointing at it says, or opens when it's clicked: what it's on doesn't see the
    /// pointer, so its card shows alone. It gives way where the line has no room for it, cutting off its name.
    fn on_a_line(mut self) -> Self {
        self.on_a_line = true;
        self
    }
}

impl<W: Waiter> RenderOnce for ReferenceChip<W> {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Self { name, chip, reference, state, references, opens, on_a_line } = self;
        let id = |what: &str| ElementId::Name(format!("{what}/{name}").into());
        let url = reference.about().map(|about| about.url.clone()).filter(|_| opens);
        let (for_menu, for_card, menu_references) = (reference.clone(), reference, references.clone());
        let menu = move |list, _: &mut Window, cx: &mut App| {
            let tie = menu_references.tie(&for_menu);
            menu(&for_menu, &tie, &menu_references, list, cx)
        };
        let chip = div()
            .id(id("reference"))
            .flex_none()
            .child(chip.when(on_a_line, look::Chip::gives_way))
            // It lets the click on, so under touch the card's own tap still shows the card.
            .when_some(url, |chip, url| chip.hand().on_click(move |_, _, cx| cx.open_url(&url)))
            .test_support()
            .right_click_menu(menu, window);
        let card = look::hover_card_with_a_button(id("reference-card")).anchor(Anchor::TopLeft).trigger(chip).content(
            move |_, window, cx| {
                let tie = references.tie(&for_card);
                card(&for_card, state, &tie, &references, window, cx)
            },
        );
        if !on_a_line {
            return card.into_any_element();
        }
        // The line under it doesn't see the pointer, so it takes no click and shows no tooltip here.
        div().min_w_0().block_mouse_except_scroll().child(card).into_any_element()
    }
}

/// A pull request named by its number, in the repository the chat's workspace is on, read as it's drawn by `drawer`.
/// A click opens it. Until the hub has said what it is, it's the plain chip, which opens nothing, so nothing around it
/// moves when the hub says.
pub fn pull_request<W: Waiter>(
    number: PullRequestNumber,
    name: impl Into<String>,
    references: &References<W>,
    drawer: W,
) -> PullRequestChip<W> {
    PullRequestChip { number, name: name.into(), references: references.clone(), drawer, on_a_line: false }
}

#[derive(IntoElement)]
#[must_use]
pub struct PullRequestChip<W: Waiter> {
    number: PullRequestNumber,
    name: String,
    references: References<W>,
    drawer: W,
    on_a_line: bool,
}

impl<W: Waiter> PullRequestChip<W> {
    /// As a line in a chat has it: it gives way where the line has no room for it, and the line doesn't see the pointer
    /// on it once its card can show.
    pub fn on_a_line(mut self) -> Self {
        self.on_a_line = true;
        self
    }
}

impl<W: Waiter> RenderOnce for PullRequestChip<W> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { number, name, references, drawer, on_a_line } = self;
        // The number alone, with its title on its card.
        let label = format!("#{}", number.get());
        let said = references.in_this_repository(number).and_then(|ask| references.read(&ask, drawer, cx));
        match said.and_then(|said| ReferenceChip::of(name, ChipSize::Regular, label.clone(), said, references)) {
            Some(chip) => chip.opens().when(on_a_line, ReferenceChip::on_a_line).into_any_element(),
            None => look::chip(ChipKind::PullRequest, ChipSize::Regular, label)
                .when(on_a_line, look::Chip::gives_way)
                .into_any_element(),
        }
    }
}

/// `None` for a kind or a state this version doesn't know, which is drawn as it was written.
pub(super) fn kind_and_state(reference: &ReferenceSaid) -> Option<(ChipKind, GithubState)> {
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
fn pull_request_state(phase: Phase) -> Option<PullRequestState> {
    Some(match phase {
        Phase::Open => PullRequestState::Open,
        Phase::Draft => PullRequestState::Draft,
        Phase::Queued(_) => PullRequestState::Queued,
        Phase::Merged => PullRequestState::Merged,
        Phase::Closed => PullRequestState::Closed,
        Phase::Unknown => return None,
    })
}
