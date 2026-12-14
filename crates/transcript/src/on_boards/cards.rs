//! One conversation about a broken build, while the agent needs an answer and when you read it again.

use client_ui::on_boards::{Approval, Response, TranscriptCard};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};

use super::approvals::actions;
use super::plan;
use crate::call_line;

const CHECK: &str = "cd signals && cargo build --locked";
const REPOS: &str = "Which repositories should I check?";
const BOTH: &str = "Both roundhouse and signals";

#[derive(Clone, Copy)]
pub enum Entry {
    Plan,
    Command,
    Question,
    Failure,
}

pub fn entry(entry: Entry) -> Undecided {
    Undecided::new(move |window, cx| match entry {
        Entry::Plan => plan::request(window, cx).into_any_element(),
        Entry::Command => Approval {
            icon: Lucide::Terminal,
            question: "Let Claude run this command?",
            target: &[],
            reason: None,
            input: div().typeset_code(window, cx).child(CHECK),
            effect: None,
            controls: actions("Run once", true),
        }
        .into_any_element(),
        Entry::Question => question(window, cx).into_any_element(),
        Entry::Failure => failure().into_any_element(),
    })
}

fn question(window: &Window, cx: &App) -> TranscriptCard {
    let colors = look::colors(cx);
    let items = [
        (BOTH, "Check that the same image works for both builds."),
        ("Only signals", "Focus on the repository that failed."),
    ];
    let options = items.into_iter().enumerate().map(|(i, (label, detail))| {
        let chosen = i == 0;
        look::list_row(("repo", i), RowSize::Regular)
            .wraps()
            .chosen(chosen)
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child((i + 1).to_string()))
            .child(
                v_flex()
                    .flex_1()
                    .child(label)
                    .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(detail)),
            )
            .children(chosen.then(|| Icon::new(Lucide::Check).sized(IconSize::Regular, window)))
    });
    let free =
        look::button("write", ButtonKind::Quiet, ControlSize::Regular, "Write an answer…").icon(Lucide::MessageSquare);
    let buttons = h_flex()
        .gap(Space::Small)
        .child(free)
        .child(div().flex_1())
        .child(look::button("skip", ButtonKind::Outlined, ControlSize::Regular, "Skip"))
        .child(look::button("answer", ButtonKind::Main, ControlSize::Regular, "Send answer"));
    TranscriptCard {
        title: REPOS,
        icon: Lucide::MessageCircleQuestionMark,
        body: v_flex().gap(Space::XSmall).children(options),
        response: Response::Waiting(buttons),
    }
}

fn failure() -> TranscriptCard {
    TranscriptCard {
        title: "Claude lost the connection",
        icon: Lucide::CircleX,
        body: div().child("The request timed out while Claude was reading the build log."),
        response: Response::Retry(
            look::button("retry", ButtonKind::Outlined, ControlSize::Regular, "Retry").into_any_element(),
        ),
    }
}

#[derive(Clone, Copy)]
pub enum History {
    BeforeChange,
    AfterChange,
}

pub fn history(history: History) -> Undecided {
    Undecided::new(move |window, _| {
        let accepted = call_line("plan", Lucide::NotebookPen, plan::TITLE)
            .note("Plan approved")
            .action(crate::rows::open_button("open-approved-plan"));
        let earlier = v_flex()
            .typeset(Type::Body, window)
            .gap(Space::Large)
            .child(call_line("question", Lucide::MessageCircleQuestionMark, REPOS).summary(BOTH))
            .child(call_line("failed", Lucide::CircleX, "Connection lost").note("Retried"))
            .child(call_line("check", Lucide::Terminal, "Run").pill(CHECK).note("Approved once"))
            .child(accepted);
        if matches!(history, History::BeforeChange) {
            return earlier.into_any_element();
        }
        earlier
            .child(
                call_line("script", Lucide::FilePen, "Base image script")
                    .summary("Linux sandbox")
                    .counts(1, 0)
                    .note("Approved"),
            )
            .child(
                div().child("I saved the script and started a rebuild. New workspaces still use the previous image."),
            )
            .into_any_element()
    })
}
