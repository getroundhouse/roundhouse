use client_ui::on_boards::Approval;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px,
};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Space, Type, Typeset as _};

use crate::call_line;
use crate::rows::denied_line;

const COMMAND: &str = "cargo test -p desktop --test ui";
const INSTEAD: &str = "Read how the sidebar gets its records first.";

#[derive(Clone, Copy)]
pub enum Placement {
    InChat,
    AboveComposer,
}

/// The gallery window and the chat that replaces its centre column.
#[derive(IntoElement, Default)]
pub struct ApprovalWindow(Vec<AnyElement>);

pub fn approval_window() -> ApprovalWindow {
    ApprovalWindow::default()
}

impl ParentElement for ApprovalWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(children);
    }
}

impl RenderOnce for ApprovalWindow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut parts = self.0.into_iter();
        div()
            .relative()
            .w(px(2208.0))
            .h(px(860.0))
            .overflow_hidden()
            .children(parts.next())
            .child(div().absolute().top(px(80.0)).left(px(561.0)).children(parts))
    }
}

/// The conversation, a request or its answer, an optional shortcut to another request and the composer.
#[derive(IntoElement)]
pub struct ApprovalChat {
    placement: Placement,
    history_height: u16,
    composer_height: Option<u16>,
    parts: Vec<AnyElement>,
}

pub fn approval_chat(placement: Placement, history_height: u16) -> ApprovalChat {
    ApprovalChat { placement, history_height, composer_height: None, parts: Vec::new() }
}

impl ApprovalChat {
    #[must_use]
    pub fn composer_height(mut self, height: u16) -> Self {
        self.composer_height = Some(height);
        self
    }
}

impl ParentElement for ApprovalChat {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.parts.extend(children);
    }
}

impl RenderOnce for ApprovalChat {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut parts = self.parts.into_iter();
        let colors = look::colors(cx);
        let phone = look::Reach::of(window) == look::Reach::Handheld;
        let log = excerpt(self.history_height).children(parts.next());
        let inset = if phone { Space::Large } else { Space::XLarge };
        let bottom = excerpt(self.composer_height.unwrap_or(if phone { 167 } else { 182 }));
        let draft = if phone { bottom } else { bottom.px(Space::Small) }.children(parts.next_back());
        let row = |part| v_flex().flex_none().px(inset).child(part);
        let card = match self.placement {
            Placement::InChat => parts.next().map(|part| row(part).pt(Space::Medium)),
            Placement::AboveComposer => None,
        };
        let shortcut = parts.next().map(|part| if phone { row(part).pb(Space::Small) } else { row(part) });
        v_flex()
            .w(px(if phone { 402.0 } else { 944.0 }))
            .h(px(if phone { 874.0 } else { 780.0 }))
            .overflow_hidden()
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(log)
            .children(card)
            .child(div().flex_1())
            .children(shortcut)
            .child(draft)
    }
}

/// A gallery picture has a caption below it. Only the picture fits in the chat.
pub fn excerpt(height: u16) -> Div {
    div().flex_none().h(px(f32::from(height))).overflow_hidden()
}

pub fn command_review(writing: bool) -> Undecided {
    Undecided::new(move |window, cx| {
        Approval {
            icon: Lucide::Terminal,
            question: "Let Claude run this command?",
            target: &[],
            reason: None,
            input: div().typeset_code(window, cx).child(COMMAND),
            effect: None,
            controls: if writing { feedback(window, cx) } else { actions("Run once", true) },
        }
        .into_any_element()
    })
}

#[derive(Clone, Copy)]
pub enum ToolRequest {
    Edit,
    Patch,
    Issue,
    Subagent,
}

impl ToolRequest {
    fn question(self) -> (&'static str, Lucide, &'static str) {
        match self {
            Self::Edit => ("Edit .claude/settings.json?", Lucide::FilePen, "Apply edit"),
            Self::Patch => ("Apply changes to two files?", Lucide::FilePen, "Apply both edits"),
            Self::Issue => ("Create this GitHub issue?", Lucide::Github, "Create issue"),
            Self::Subagent => ("Run this command?", Lucide::Terminal, "Run once"),
        }
    }
}

#[derive(IntoElement)]
pub struct ToolReview {
    request: ToolRequest,
    height: u16,
    details: Vec<AnyElement>,
}

pub fn tool_review(request: ToolRequest, height: u16) -> ToolReview {
    ToolReview { request, height, details: Vec::new() }
}

impl ParentElement for ToolReview {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.details.extend(children);
    }
}

impl RenderOnce for ToolReview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let request = self.request;
        let (question, icon, action) = request.question();
        let colors = look::colors(cx);
        let target: &'static [(&str, &str)] = match request {
            ToolRequest::Issue => &[("MCP server", "GitHub (Northwind)"), ("Tool", "create_issue")],
            ToolRequest::Subagent => &[("Subagent", "Review lane: correctness"), ("Waiting", "2 more requests")],
            ToolRequest::Edit | ToolRequest::Patch => &[],
        };
        let note = match request {
            ToolRequest::Subagent => {
                Some(div().text_color(colors.warning).child("The command reads the directory to delete from a file."))
            }
            ToolRequest::Patch => Some(
                div()
                    .typeset(Type::Detail, window)
                    .text_color(colors.text_muted)
                    .child("Also adds crates/depot/src/lib.rs. Scroll to review both files."),
            ),
            ToolRequest::Edit | ToolRequest::Issue => None,
        };
        let input = v_flex().gap(Space::Small).child(excerpt(self.height).children(self.details)).children(note);
        Approval {
            icon,
            question,
            target,
            reason: None,
            input,
            effect: None,
            controls: actions(action, !matches!(request, ToolRequest::Patch)),
        }
    }
}

pub(super) fn actions(action: &'static str, accepts_words: bool) -> Div {
    let feedback = look::button("feedback", ButtonKind::Quiet, ControlSize::Regular, "Deny with feedback…")
        .icon(Lucide::MessageSquare);
    h_flex()
        .gap(Space::Small)
        .children(accepts_words.then_some(feedback))
        .child(div().flex_1())
        .child(look::button("deny", ButtonKind::Outlined, ControlSize::Regular, "Deny"))
        .child(look::on_boards::main_action(look::button("approve", ButtonKind::Main, ControlSize::Regular, action)))
}

fn feedback(window: &mut Window, cx: &mut App) -> Div {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(INSTEAD));
    v_flex()
        .gap(Space::Small)
        .child(div().emphasis().child("Tell the agent what to do instead"))
        .child(look::field("instead", &input, look::FieldKind::Boxed, ControlSize::Regular))
        .child(
            h_flex()
                .justify_end()
                .gap(Space::Small)
                .child(look::button("cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel"))
                .child(look::on_boards::main_action(look::button(
                    "send",
                    ButtonKind::Main,
                    ControlSize::Regular,
                    "Deny and send",
                ))),
        )
}

pub fn waiting_to_review(waiting: &'static str, title: &'static str) -> Undecided {
    review_at(waiting, title, client_ui::CardLocation::Below)
}

pub fn review_at(waiting: &'static str, title: &'static str, location: client_ui::CardLocation) -> Undecided {
    Undecided::new(move |window, cx| {
        let mark = Icon::new(Lucide::MessageCircleQuestionMark)
            .sized(IconSize::Regular, window)
            .text_color(look::colors(cx).needs_you)
            .into_any_element();
        client_ui::TranscriptCard::review("go-to", mark, waiting, title, location).into_any_element()
    })
}

pub fn answered_tool(approved: bool) -> Undecided {
    Undecided::new(move |window, cx| {
        let command = call_line("tests", Lucide::Terminal, "Run").pill(COMMAND);
        if approved {
            command.note("Approved once").into_any_element()
        } else {
            v_flex().child(command).child(denied_line(Some(INSTEAD), Some(INSTEAD), window, cx)).into_any_element()
        }
    })
}
