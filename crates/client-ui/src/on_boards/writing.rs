//! Hold a draft and its caret still while the board compares where the next keystroke goes.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{
    ButtonKind, CardKind, CardWidth, ControlSize, Corner, EDGE, IconSize, IconSizing as _, KeyKind, Shaped as _, Space,
    Strength, Type, Typeset as _,
};

use crate::model_selection::SelectionLabel;
use crate::{Response, TranscriptCard};

#[derive(Clone, Copy)]
pub enum Drafts {
    Question,
    Chat,
    Queued(Queue),
    Code(Comment),
}

#[derive(Clone, Copy)]
pub enum Queue {
    Waiting,
    Editing,
    InChat,
    Saved,
}

#[derive(Clone, Copy)]
pub enum Comment {
    Writing,
    ReadingCode,
    Editing,
    Saved,
}

#[derive(Clone, Copy)]
pub enum Reply {
    Answer,
    Note,
}

#[derive(IntoElement)]
pub struct WritingSample {
    drafts: Drafts,
    scene: Vec<AnyElement>,
}

/// The scene supplies the actual composer below the second draft, or the code above a comment.
pub fn drafts(drafts: Drafts) -> WritingSample {
    WritingSample { drafts, scene: Vec::new() }
}

impl ParentElement for WritingSample {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scene.extend(children);
    }
}

impl RenderOnce for WritingSample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let sample = Sample { window, cx };
        let pane = sample.pane();
        let top = match self.drafts {
            Drafts::Question | Drafts::Chat => {
                let question = sample.question(matches!(self.drafts, Drafts::Question));
                pane.child(div().px(Space::Medium).pb(Space::XLarge).child(question))
            }
            Drafts::Code(state) => {
                let colors = look::colors(cx);
                // The two-pixel guide starts at 35 in the file scene. Carry it through the gap above the draft.
                let gap = div()
                    .h(Space::Medium)
                    .ml(px(35.0))
                    .w(look::QUOTE_RULE)
                    .when(!matches!(state, Comment::Saved), |guide| guide.bg(colors.brand));
                return pane
                    .p_0()
                    .children(self.scene)
                    .child(gap)
                    .child(div().px(Space::Large).pb(Space::Small).child(sample.comment(state)));
            }
            Drafts::Queued(state) => {
                let rows = sample.queue(state);
                pane.children(crate::composer_tray(vec![rows.into_any_element()], window, cx))
            }
        };
        top.children(self.scene)
    }
}

struct Sample<'a> {
    window: &'a Window,
    cx: &'a App,
}

impl Sample<'_> {
    fn pane(&self) -> Div {
        let colors = look::colors(self.cx);
        v_flex().w_full().p(Space::Large).bg(colors.pane).text_color(colors.text).typeset(Type::Body, self.window)
    }

    fn detail(&self, words: &'static str) -> Div {
        div().typeset(Type::Detail, self.window).text_color(look::colors(self.cx).text_muted).child(words)
    }

    fn edge(&self, focused: bool) -> Div {
        let line = if focused { look::surfaces(self.cx).field_focus } else { look::colors(self.cx).control_edge };
        v_flex().w_full().border(EDGE).border_color(line)
    }

    fn words(&self, text: &'static str, focused: bool) -> Div {
        let caret = div().w(EDGE).h(Type::Body.lines(1.25, self.window)).bg(look::colors(self.cx).brand);
        h_flex().w_full().child(text).when(focused, |line| line.child(caret))
    }

    fn field(&self, text: &'static str, focused: bool, lines: f32) -> Div {
        self.edge(focused)
            .corners(Corner::Control)
            .bg(Strength::Strong.of(look::colors(self.cx).control_edge))
            .p(Space::Medium)
            .child(div().min_h(Type::Body.default_lines(self.window) * lines).child(self.words(text, focused)))
    }

    fn question(&self, focused: bool) -> TranscriptCard {
        let size = ControlSize::Regular;
        let skip = look::button("skip", ButtonKind::Outlined, size, "Skip");
        let send = look::button("answer", ButtonKind::Main, size, "Send answer")
            .when(focused, |b| b.after(look::key(KeyKind::Plain, "secondary-enter")));
        let actions = h_flex().justify_end().gap(Space::Small).child(skip).child(send);
        TranscriptCard {
            icon: IconName::MessageCircleQuestionMark,
            title: "Where should the PR state appear?".into(),
            body: self.field("In the sidebar, beside the workspace name.", focused, 2.0),
            response: Response::Waiting(actions),
        }
    }

    fn queue(&self, state: Queue) -> Div {
        let title = self.detail("Queued · 3").px(Space::Medium).pt(Space::Small).pb(Space::XSmall);
        let row = |prompt| {
            crate::queued_prompt_row().h(ControlSize::Small.height(self.window) + Space::Small.size()).child(prompt)
        };
        let clip = Icon::new(IconName::Paperclip)
            .sized(IconSize::Regular, self.window)
            .text_color(look::colors(self.cx).text_muted);
        let first = row("Add the PR state to the header as well.").child(clip);
        let edited = "Open a draft PR after that.";
        let second = match state {
            Queue::Waiting => row("Then open a draft PR for all of it."),
            Queue::Saved => row(edited),
            Queue::Editing | Queue::InChat => {
                let focused = matches!(state, Queue::Editing);
                let actions = edit_actions("Save", ControlSize::Small, focused);
                let editor = self
                    .edge(focused)
                    .corners(Corner::Control)
                    .bg(look::colors(self.cx).inset)
                    .p(Space::Small)
                    .child(div().p(Space::XSmall).child(self.words(edited, focused)))
                    .child(div().pt(Space::Medium).child(actions));
                div().p(Space::XSmall).child(editor)
            }
        };
        let third = row("Check the CLI output too.").when(matches!(state, Queue::Waiting | Queue::Saved), |row| {
            let model =
                SelectionLabel { number: None, model: "Sonnet".into(), effort: Some("Low".into()), speed: None };
            row.justify_between().child(model.queued(self.window, self.cx))
        });
        let rows = v_flex().px(Space::XSmall).pb(Space::XSmall).child(first).child(second).child(third);
        v_flex().w_full().child(title).child(rows)
    }
}

fn edit_actions(label: &'static str, size: ControlSize, focused: bool) -> Div {
    let cancel = look::button("cancel", ButtonKind::Quiet, size, "Cancel");
    let save = look::button("save", ButtonKind::Main, size, label)
        .when(focused, |b| b.after(look::key(KeyKind::Plain, "enter")));
    h_flex().justify_end().gap(Space::Small).child(cancel).child(save)
}

pub fn proposal_fields(focus: Reply) -> Undecided {
    Undecided::new(move |window, cx| {
        let sample = Sample { window, cx };
        let size = ControlSize::Small;
        let chosen = look::button("choice", ButtonKind::Edged, size, "Chosen").icon(IconName::Check).on(true);
        let header =
            h_flex().justify_between().child(div().typeset(Type::Heading, window).child("Your answer")).child(chosen);
        let answer = look::card(CardKind::InPlace, CardWidth::Fills).child(header).child(sample.field(
            "Keep the wait on the dispatcher’s board.",
            matches!(focus, Reply::Answer),
            2.0,
        ));
        let send = look::button("send", ButtonKind::Main, ControlSize::Regular, "Send")
            .when(matches!(focus, Reply::Note), |b| b.after(look::key(KeyKind::Plain, "enter")));
        let actions = h_flex().justify_between().child(sample.detail("1 of 2 answered")).child(send);
        let note = v_flex()
            .w_full()
            .gap(Space::Small)
            .p(Space::Medium)
            .corners(Corner::Card)
            .border(EDGE)
            .border_color(look::colors(cx).edge)
            .bg(look::colors(cx).raised)
            .child(sample.detail("Note on the proposal"))
            .child(sample.field("I’ll check the timetable.", matches!(focus, Reply::Note), 1.0))
            .child(actions);
        sample.pane().gap(Space::Large).child(answer).child(note).into_any_element()
    })
}

impl Sample<'_> {
    fn comment(&self, state: Comment) -> Div {
        let colors = look::colors(self.cx);
        let focused = matches!(state, Comment::Writing | Comment::Editing);
        let saved = matches!(state, Comment::Saved);
        let range = self.detail("Lines 23–27").flex_1();
        let bar = h_flex().gap(Space::XSmall).child(range);
        let bar = if saved {
            let size = ControlSize::Small;
            let add =
                look::button("add", ButtonKind::Borderless, size, "Add to chat").icon(IconName::MessageSquarePlus);
            let more = look::icon_button("more", ButtonKind::Quiet, size, IconName::Ellipsis);
            bar.child(add).child(more)
        } else {
            let label = if matches!(state, Comment::Editing) { "Save" } else { "Comment" };
            bar.child(edit_actions(label, ControlSize::Regular, focused))
        };
        let words = self.words("If two trains leave at the same time, which one do we show?", focused);
        let text = div().child(words).when(!saved, |d| d.min_h(Type::Body.default_lines(self.window) * 3.0));
        self.edge(focused)
            .when(saved, |d| d.border_color(colors.inset))
            .bg(colors.inset)
            .corners(Corner::Card)
            .pt(Space::Large)
            .pl(Space::Large)
            .pr(Space::Medium)
            .pb(if saved { Space::Small } else { Space::Medium })
            .gap(Space::Small)
            .child(text)
            .child(bar)
    }
}
