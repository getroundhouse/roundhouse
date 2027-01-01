use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use super::{ChipKind, ChipSize, GithubState, IssueState, PullRequestState};
use crate::baseline::LineText;
use crate::colors::{Colors, colors};
use crate::counts::{LinesKind, lines_changed};
use crate::file_icons::{file_icon_at, folder_icon};
use crate::icon_sizes::IconSizing as _;
use crate::shape::{Corner, EDGE, Shaped as _};
use crate::space::Space;
use crate::typography::Typeset as _;
use crate::{Hand as _, Input, Menu, Moving, MovingMarks, RightClickMenu as _, Signal, Tooltipped as _, Work};

/// For a file or a folder, `names` is its path, of which it shows the last part.
pub fn chip(kind: ChipKind, size: ChipSize, names: impl Into<SharedString>) -> Chip {
    Chip {
        kind,
        size,
        label: None,
        marked_label: None,
        closes: None,
        names: names.into(),
        lines: None,
        changed: None,
        gone: false,
        state: None,
        title: None,
        doing: None,
        marks: None,
        tint: None,
        leads_nowhere: false,
        gives_way: false,
        action: None,
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct Chip {
    kind: ChipKind,
    size: ChipSize,
    names: SharedString,
    label: Option<SharedString>,
    marked_label: Option<AnyElement>,
    closes: Option<AnyElement>,
    lines: Option<(u32, Option<u32>)>,
    changed: Option<(usize, usize)>,
    gone: bool,
    state: Option<GithubState>,
    title: Option<SharedString>,
    /// What a workspace's or a chat's agents are doing, and its pull request's work.
    doing: Option<(Signal, Work)>,
    /// What paints that mark over the view it's in, where the view's drawing is cached.
    marks: Option<MovingMarks>,
    tint: Option<Ink>,
    action: Option<(ElementId, Action)>,
    leads_nowhere: bool,
    gives_way: bool,
}

type BuildMenu = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

enum Action {
    Open { open: Box<dyn Fn(&mut App)>, shares_hover: bool, menu: Option<BuildMenu> },
    Explain(SharedString),
}

const TITLE_WIDTH: Pixels = px(240.0);

/// A colour taken from the theme, as a role or a board's draft of one that isn't in the palette yet.
pub(crate) type Ink = fn(&Colors) -> Hsla;

impl Chip {
    /// Between parts of a chip, where a small space is too wide and the next step down crowds the file icon.
    pub const INSIDE: Pixels = px(6.0);

    /// A removable chip keeps the button beside its name, even when the name gives way.
    pub fn on_remove(
        mut self,
        id: impl Into<ElementId>,
        remove: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let button = crate::icon_button(
            id,
            crate::ButtonKind::Quiet,
            crate::ControlSize::Small,
            gpui_kit::component::IconName::Close,
        )
        .accessibility_label(format!("Remove {}", self.name()))
        .keeps_its_press()
        .on_click(remove);
        self.closes = Some(button.into_any_element());
        self
    }

    /// A link within a row. Opening the link leaves the row itself alone.
    pub fn on_click(mut self, id: ElementId, open: impl Fn(&mut App) + 'static) -> Self {
        self.action = Some((id, Action::Open { open: Box::new(open), shares_hover: false, menu: None }));
        self
    }

    /// What a right-click on a link offers.
    pub fn right_click_menu(mut self, build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static) -> Self {
        if let Some((_, Action::Open { menu, .. })) = &mut self.action {
            *menu = Some(Box::new(build));
        }
        self
    }

    /// Keep a preview on the whole row open while the pointer crosses onto this link.
    pub fn shares_hover(mut self) -> Self {
        if let Some((_, Action::Open { shares_hover, .. })) = &mut self.action {
            *shares_hover = true;
        }
        self
    }

    /// A link whose destination no longer exists. Pointing at it explains why.
    pub fn unresolved(mut self, id: ElementId, why: impl Into<SharedString>) -> Self {
        self.action = Some((id, Action::Explain(why.into())));
        self.leads_nowhere()
    }

    /// Shows the lines from `first`, counting from 1, to `last`, or to the file's end. A regular chip's only, since
    /// code's type doesn't come as small as a small chip's words.
    pub fn lines(mut self, first: u32, last: Option<u32>) -> Self {
        self.lines = Some((first, last));
        self
    }

    /// A regular chip's only, as its lines are.
    pub fn changed(mut self, added: usize, removed: usize) -> Self {
        self.changed = Some((added, removed));
        self
    }

    pub fn gone(mut self, gone: bool) -> Self {
        self.gone = gone;
        self
    }

    /// An issue's state for an issue's chip, and a pull request's for a pull request's. Without it, its mark is muted,
    /// as what isn't known yet.
    pub fn state(mut self, state: impl Into<GithubState>) -> Self {
        self.state = Some(state.into());
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The words of a link to the file. Its path still decides the icon.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The same label with the matches from Find marked on it.
    pub fn marked_label(mut self, drawn: impl IntoElement) -> Self {
        self.marked_label = Some(drawn.into_any_element());
        self
    }

    /// The name shown on the chip, also used when a containing control reads it out.
    pub fn name(&self) -> SharedString {
        if let Some(label) = &self.label {
            return label.clone();
        }
        match self.kind {
            ChipKind::File | ChipKind::Folder => {
                let path = self.names.trim_end_matches('/');
                path.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(path).to_string().into()
            }
            ChipKind::Subagent
            | ChipKind::Server
            | ChipKind::Site
            | ChipKind::Proposal
            | ChipKind::Issue
            | ChipKind::PullRequest
            | ChipKind::WorkspaceOrChat => self.names.clone(),
        }
    }

    pub(super) fn lines_written(&self) -> Option<String> {
        let (first, last) = self.lines?;
        Some(match last {
            Some(last) if last == first => format!(":{first}"),
            Some(last) => format!(":{first}\u{2013}{last}"),
            None => format!(":{first}\u{2013}"),
        })
    }

    /// What it's been given that it can't be drawn with, such as lines on a small chip, as a sentence. A caller that
    /// builds one from what someone wrote, as a design's board does, refuses it with this rather than draw it.
    pub fn fault(&self) -> Option<String> {
        if self.size == ChipSize::Small && self.closes.is_some() {
            return Some("a small chip is too short for a remove button".to_string());
        }
        if self.size == ChipSize::Small && (self.lines.is_some() || self.changed.is_some()) {
            return Some(
                "a small chip has no lines or what changed, since code's type doesn't come as small as its words"
                    .to_string(),
            );
        }
        if self.doing.is_some() && self.kind != ChipKind::WorkspaceOrChat {
            return Some(format!("{:?}'s chip given what a workspace or a chat is doing", self.kind));
        }
        let fits = matches!(
            (self.kind, self.state),
            (_, None)
                | (ChipKind::Issue, Some(GithubState::Issue(_)))
                | (ChipKind::PullRequest, Some(GithubState::PullRequest(_)))
        );
        (!fits).then(|| format!("{:?}'s chip given {:?}, which is another kind's state", self.kind, self.state))
    }

    fn check(&self) {
        let fault = self.fault();
        debug_assert!(fault.is_none(), "{}", fault.unwrap_or_default());
    }

    fn state_mark(&self, unknown: IconName, window: &Window, cx: &App) -> AnyElement {
        let (name, color) = match self.state {
            Some(state) => (state.icon(), state.color(cx)),
            None => (unknown, colors(cx).text_muted),
        };
        Icon::new(name).flex_none().sized(self.size.mark(), window).text_color(color).into_any_element()
    }

    /// Gives way in a line too narrow for it, cutting off its name.
    pub fn gives_way(mut self) -> Self {
        self.gives_way = true;
        self
    }

    /// What a workspace's or a chat's agents are doing, and its pull request's work, which its mark shows as the
    /// sidebar's and a chat's tab's do. A chat's work is [`Work::NoPr`], since a pull request is its workspace's.
    /// Without it, the mark is an idle one's.
    pub fn doing(mut self, signal: Signal, work: Work) -> Self {
        self.doing = Some((signal, work));
        self
    }

    /// In a view whose drawing is cached, such as a transcript's rows, `marks` paints its mark over the view, as
    /// [`MovingMarks`] says, so one that moves doesn't draw the whole view again on every frame.
    pub fn marks_painted_by(mut self, marks: &MovingMarks) -> Self {
        self.marks = Some(marks.clone());
        self
    }

    pub(crate) fn tinted(mut self, ink: Ink) -> Self {
        self.tint = Some(ink);
        self
    }

    pub(crate) fn leads_nowhere(mut self) -> Self {
        self.leads_nowhere = true;
        self
    }

    fn mark(&self, window: &Window, cx: &App) -> AnyElement {
        let mark = self.size.mark();
        let tinted = |name: IconName, color| Icon::new(name).flex_none().sized(mark, window).text_color(color);
        if self.leads_nowhere {
            return tinted(IconName::Unlink, colors(cx).error).into_any_element();
        }
        let icon = |name: IconName| tinted(name, colors(cx).text_muted).into_any_element();
        match self.kind {
            ChipKind::File => file_icon_at(&self.names, mark, window, cx),
            ChipKind::Folder => folder_icon(false, window, cx).sized(mark, window).into_any_element(),
            ChipKind::Subagent => icon(IconName::Bot),
            ChipKind::Server => icon(IconName::Plug),
            ChipKind::Site => icon(IconName::Globe),
            ChipKind::Proposal => match self.tint {
                Some(ink) => tinted(IconName::Split, ink(colors(cx))).into_any_element(),
                None => icon(IconName::Split),
            },
            ChipKind::Issue => self.state_mark(IssueState::Open.icon(), window, cx),
            ChipKind::PullRequest => self.state_mark(PullRequestState::Open.icon(), window, cx),
            ChipKind::WorkspaceOrChat => {
                let (signal, work) = self.doing.unwrap_or((Signal::Idle, Work::NoPr));
                match &self.marks {
                    Some(marks) => marks.room(Moving::Mark(signal, work)).into_any_element(),
                    None => crate::mark(signal, work, crate::Size::Inline, cx).into_any_element(),
                }
            }
        }
    }
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = self.size.height(window);
        let colors = colors(cx);
        self.check();
        let (name, lines, mark) = (self.name(), self.lines_written(), self.mark(window, cx));
        // What's after the name is in code's type, which would ride higher than the name if each were centred, so both
        // go on body text's baseline.
        let regular = self.size == ChipSize::Regular;
        let text = (regular && (lines.is_some() || self.changed.is_some())).then(|| LineText::new(window, cx));
        let name = div()
            .min_w_0()
            .truncate()
            .when(self.gone, |name| name.line_through().text_color(colors.text_muted))
            .when(self.leads_nowhere, |name| name.text_color(colors.text_muted))
            .child(self.marked_label.unwrap_or_else(|| name.into_any_element()));
        let name = match &text {
            Some(text) => text.body.set(name.relative()),
            None => name.typeset(self.size.text(), window),
        };
        let lines = lines.zip(text.as_ref()).map(|(lines, text)| {
            text.code.set(div().relative().flex_none().text_color(colors.text_muted).child(lines))
        });
        let changed = self
            .changed
            .zip(text.as_ref())
            .map(|((added, removed), text)| lines_changed(LinesKind::Plain, added, removed).placed(&text.code));
        let title = self.title.map(|title| {
            div()
                .min_w_0()
                .max_w(TITLE_WIDTH)
                .truncate()
                .typeset(self.size.text(), window)
                .text_color(colors.text_muted)
                .child(title)
        });
        let chip = h_flex()
            .flex_none()
            .when(self.gives_way, |chip| chip.flex_shrink(1.0))
            .min_w_0()
            .h(height)
            .gap(Self::INSIDE)
            .pl(Self::INSIDE)
            .when(self.closes.is_none(), |chip| chip.pr(Space::Small))
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(colors.control_edge)
            .bg(colors.raised)
            .text_color(colors.text)
            .whitespace_nowrap()
            .child(mark)
            .child(name)
            .children(lines)
            .children(changed)
            .children(title)
            .children(self.closes);
        let Some((id, action)) = self.action else { return chip.into_any_element() };
        action.attach(chip, id, window, colors.raised_hover)
    }
}

impl Action {
    fn attach(self, chip: Div, id: ElementId, window: &Window, hover: Hsla) -> AnyElement {
        // The row behind a link has its own hover and click, even when the link can only explain why it's broken.
        let shares_hover = matches!(self, Action::Open { shares_hover: true, .. });
        let chip = chip
            .id(id)
            .when(!shares_hover, gpui_kit::InteractiveElement::block_mouse_except_scroll)
            .when(Input::of(window) == Input::Pointer, |chip| chip.hover(move |style| style.bg(hover)))
            .test_support();
        match self {
            Action::Open { open, menu, .. } => {
                let chip = chip.hand().role(Role::Link).on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    open(cx);
                });
                match menu {
                    Some(menu) => chip.right_click_menu(menu, window).into_any_element(),
                    None => chip.into_any_element(),
                }
            }
            Action::Explain(why) => chip.says(why, window).into_any_element(),
        }
    }
}
