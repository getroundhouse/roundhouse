//! Ordinary questions while the person is deciding. One call shares a footer, even when it has several pages.

use client_ui::on_boards::{Response, TranscriptCard};
use client_ui::references::Links;
use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, Size, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{
    ButtonKind, ControlSize, IconSize, IconSizing as _, Reach, RowSize, Shaped as _, Space, Type, Typeset as _,
};

type Choices = &'static [(&'static str, &'static str)];

pub(super) const BADGE: &str = "What should the PR badge show?";
pub(super) const BADGE_CHOICES: Choices = &[
    ("Status only", "Leave more room for the branch name."),
    ("Status and number", "Show which PR belongs to each workspace."),
];
const PLACES: Choices = &[("Sidebar", ""), ("Workspace tabs", ""), ("Home", "")];
const TOOLTIP: &str = "What should the tooltip say?";

#[derive(Clone, Copy)]
pub enum Answer {
    Unselected,
    Selected,
    PrTitle,
    Guide,
    Start,
    FixedChoices,
    Custom,
    Several,
    WithText,
    Listening,
    Dictated,
    Empty,
    Written,
    First,
    Second,
    ThirdBlank,
    Complete,
}

#[derive(Clone, Copy)]
enum Writing {
    Unavailable,
    Offered,
    Field(&'static str),
    Live { saved: &'static str, hearing: &'static str },
}

struct Form {
    title: &'static str,
    context: Option<&'static str>,
    choices: Choices,
    several: bool,
    picked: &'static [usize],
    writing: Writing,
}

fn badge() -> Form {
    Form {
        title: BADGE,
        context: None,
        choices: BADGE_CHOICES,
        several: false,
        picked: &[0],
        writing: Writing::Offered,
    }
}

fn places() -> Form {
    Form {
        title: "Where should the badge appear?",
        context: None,
        choices: PLACES,
        several: true,
        picked: &[0, 2],
        writing: Writing::Offered,
    }
}

fn text_answer(title: &'static str, words: &'static str) -> Form {
    Form { title, context: None, choices: &[], several: false, picked: &[], writing: Writing::Field(words) }
}

struct Page {
    number: usize,
    answered: usize,
}

pub fn answer(example: Answer) -> Undecided {
    use Answer::{
        Complete, Custom, Dictated, Empty, First, FixedChoices, Guide, Listening, PrTitle, Second, Selected, Several,
        Start, ThirdBlank, Unselected, WithText, Written,
    };
    let (form, page) = match example {
        Unselected => (Form { picked: &[], ..badge() }, None),
        Selected => (badge(), None),
        PrTitle => (text_answer("What should the PR title be?", "Show PR status by workspace"), None),
        Guide => (
            Form {
                title: "May I remove the exception for the GitHub guide?",
                context: Some(
                    "The guide now passes the sentence length check. The policy test fails because the exception is unused.",
                ),
                choices: &[
                    ("Remove it", "Apply the same limit as the other pages."),
                    ("Keep it for now", "Leave the policy test failing."),
                ],
                picked: &[],
                ..badge()
            },
            None,
        ),
        Start => (Form { picked: &[], ..badge() }, Some(Page { number: 1, answered: 0 })),
        FixedChoices => (Form { writing: Writing::Unavailable, ..badge() }, None),
        Custom => (Form { picked: &[], writing: Writing::Field("Just the PR number"), ..badge() }, None),
        Several => (Form { writing: Writing::Unavailable, ..places() }, None),
        WithText => (Form { writing: Writing::Field("On Home, hide merged PRs."), ..places() }, None),
        Listening => (
            Form {
                writing: Writing::Live {
                    saved: "Only show open PRs.\nKeep the badge on the right.",
                    hearing: "when the sidebar gets narrow shorten the branch name first so the badge stays visible",
                },
                ..places()
            },
            None,
        ),
        Dictated => (
            Form {
                writing: Writing::Field(
                    "Only show open PRs.\nKeep the badge on the right.\nWhen the sidebar gets narrow, shorten the branch name first so the badge stays visible.",
                ),
                ..places()
            },
            None,
        ),
        Empty => (text_answer(TOOLTIP, ""), None),
        Written => (text_answer(TOOLTIP, "Open pull request"), None),
        First => (badge(), Some(Page { number: 1, answered: 1 })),
        Second => (places(), Some(Page { number: 2, answered: 2 })),
        ThirdBlank => (text_answer(TOOLTIP, ""), Some(Page { number: 3, answered: 2 })),
        Complete => (text_answer(TOOLTIP, "Open pull request"), Some(Page { number: 3, answered: 3 })),
    };
    Undecided::new(move |window, cx| {
        window
            .with_id(("question", example as usize), |window| card(&form, page.as_ref(), window, cx).into_any_element())
    })
}

pub(super) fn question(title: &'static str, choices: Choices, window: &mut Window, cx: &mut App) -> TranscriptCard {
    card(&Form { title, choices, ..badge() }, None, window, cx)
}

fn card(form: &Form, page: Option<&Page>, window: &mut Window, cx: &mut App) -> TranscriptCard {
    let rows = (0..form.choices.len()).map(|i| choice(form, i, window, cx));
    let mut body = v_flex().gap(Space::Medium);
    if let Some(context) = form.context {
        body = body.child(div().text_color(look::colors(cx).text_muted).child(context));
    }
    if !form.choices.is_empty() {
        body = body.child(v_flex().gap(Space::XSmall).children(rows));
    }
    let writing =
        if page.is_some() && matches!(form.writing, Writing::Offered) { Writing::Field("") } else { form.writing };
    let placeholder = if form.picked.is_empty() { "Write an answer…" } else { "Add a note…" };
    match writing {
        Writing::Field(words) => body = body.child(editor(placeholder, words, None, window, cx)),
        Writing::Live { saved, hearing } => body = body.child(editor(placeholder, saved, Some(hearing), window, cx)),
        Writing::Offered | Writing::Unavailable => {}
    }
    let answered = !form.picked.is_empty() || matches!(writing, Writing::Field(words) if !words.is_empty());
    let actions = if matches!(writing, Writing::Live { .. }) {
        recording(cx)
    } else {
        body = body.children(page.map(|page| pager(page, window, cx)));
        footer(writing, page, answered, window)
    };
    TranscriptCard {
        title: form.title,
        icon: Lucide::MessageCircleQuestionMark,
        body,
        response: Response::Waiting(actions),
    }
}

struct AnswerField {
    editor: MessageEditor,
    links: Links<()>,
}

fn editor(
    placeholder: &'static str,
    words: &'static str,
    live: Option<&'static str>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let field = window.use_keyed_state("answer", cx, |window, cx| {
        // The board supplies the live words so it can show a recording without starting one.
        let options = MessageOptions::new(dictation_ui::Place::Answer, placeholder, 2..=6).dictation_enabled(false);
        let editor = MessageEditor::new(
            options,
            |_, _, _| dictation_ui::About::default(),
            |_, _, _, _| {},
            |_, _, _, _, _| {},
            window,
            cx,
        );
        editor.restore_at_end(words.to_owned(), window, cx);
        AnswerField { editor, links: Links::for_editor(cx) }
    });
    let text = field.update(cx, |field, cx| {
        field.editor.writing_area(
            &field.links,
            Size::default(),
            None,
            |input| input.typeset(Type::Body, window),
            window,
            cx,
        )
    });
    let colors = look::colors(cx);
    let interim = live.map(|heard| {
        div()
            .w_full()
            .px(Size::default().input_px())
            .pb(Space::Small)
            .typeset(Type::Body, window)
            .text_color(colors.text_muted)
            .child(heard)
    });
    v_flex()
        .w_full()
        .p(Space::XSmall)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(if live.is_some() { colors.brand } else { colors.control_edge })
        .bg(colors.raised)
        .child(text)
        .children(interim)
}

fn recording(cx: &App) -> Div {
    let size = ControlSize::Regular;
    let cancel = look::button("cancel", ButtonKind::Borderless, size, "Esc");
    let square = div().size(px(9.0)).corners(look::Corner::Glyph).bg(look::colors(cx).brand);
    let finish =
        look::glyph_button("stop", ButtonKind::Borderless, size, square).accessibility_label("Finish dictation");
    h_flex().justify_end().gap(Space::Small).child(cancel).child(finish)
}

fn choice(form: &Form, i: usize, window: &Window, cx: &App) -> impl IntoElement {
    let colors = look::colors(cx);
    let (label, detail) = form.choices[i];
    let muted = || div().typeset(Type::Detail, window).text_color(colors.text_muted);
    let chosen = form.picked.contains(&i);
    let first_line = || h_flex().flex_none().h(Type::Body.default_lines(window)).items_center();
    let prefix = if form.several {
        look::checkbox(chosen, window, cx)
    } else {
        muted().w(Type::Body.size(window)).text_center().child((i + 1).to_string()).into_any_element()
    };
    look::list_row(("choice", i), RowSize::Regular)
        .wraps()
        .chosen(chosen)
        .child(first_line().child(prefix))
        .child(v_flex().min_w_0().flex_1().child(label).children((!detail.is_empty()).then(|| muted().child(detail))))
        .children(
            (chosen && !form.several)
                .then(|| first_line().child(Icon::new(Lucide::Check).sized(IconSize::Regular, window))),
        )
}

fn pager(page: &Page, window: &Window, cx: &App) -> Div {
    let arrow =
        |id: &'static str, icon, off| look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, icon).off(off);
    let hint = match page.answered {
        0 => "None answered",
        1 => "Sending skips 2 questions.",
        2 => "Sending skips 1 question.",
        _ => "All answered",
    };
    h_flex()
        .gap(Space::XSmall)
        .typeset(Type::Detail, window)
        .child(arrow("back", Lucide::ChevronLeft, page.number == 1))
        .child(format!("{} of 3", page.number))
        .child(arrow("next", Lucide::ChevronRight, page.number == 3))
        .child(div().flex_1())
        .child(div().text_color(look::colors(cx).text_muted).child(hint))
}

fn footer(writing: Writing, page: Option<&Page>, answered: bool, window: &Window) -> Div {
    let write = if Reach::of(window) == Reach::Handheld { "Write…" } else { "Write an answer…" };
    let free = look::button("write", ButtonKind::Quiet, ControlSize::Regular, write).icon(Lucide::MessageSquare);
    let (skip, send, off) = match page.map(|p| p.answered) {
        None => ("Skip", "Send answer", !answered),
        Some(0) => ("Skip all 3", "Send answers", true),
        Some(1) => ("Skip all 3", "Send 1 answer", false),
        Some(2) => ("Skip all 3", "Send 2 answers", false),
        Some(_) => ("Skip all 3", "Send 3 answers", false),
    };
    h_flex()
        .gap(Space::Small)
        .children(matches!(writing, Writing::Offered).then_some(free))
        .child(div().flex_1())
        .child(look::button("skip", ButtonKind::Outlined, ControlSize::Regular, skip))
        .child(look::button("answer", ButtonKind::Main, ControlSize::Regular, send).off(off))
}
