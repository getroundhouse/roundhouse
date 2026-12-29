//! Requests in the transcript and what stays there once answered.

use client_ui::Approval;
use client_ui::on_boards::{Response, TranscriptCard};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::{App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ControlSize, Reach, Space, Type, Typeset as _};

use super::approvals::actions;
use super::plan;
use super::questions::{BADGE, BADGE_CHOICES, question};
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
            question: "Let Claude run this command?".into(),
            target: Vec::new(),
            reason: None,
            input: Some(div().typeset_code(window, cx).child(CHECK)),
            effect: None,
            controls: actions("Run once", true),
        }
        .into_any_element(),
        Entry::Question => question(
            REPOS,
            &[
                (BOTH, "Check that the same image works for both builds."),
                ("Only signals", "Focus on the repository that failed."),
            ],
            window,
            cx,
        )
        .into_any_element(),
        Entry::Failure => failure(
            "Claude lost the connection",
            "The request timed out while Claude was reading the build log.",
            window,
            cx,
        )
        .into_any_element(),
    })
}

pub fn badge_question(steer: Option<&'static str>) -> Undecided {
    Undecided::new(move |window, cx| {
        let card = question(BADGE, BADGE_CHOICES, window, cx);
        v_flex()
            .gap(Space::Large)
            .typeset(Type::Body, window)
            .child(card)
            .child(
                v_flex()
                    .px(if Reach::of(window) == Reach::Handheld { Space::Medium } else { Space::XLarge })
                    .gap(Space::Large)
                    .child(div().child("I’ll trace the feed back to the hub."))
                    .child(call_line("read", Lucide::FileText, "Read").chip(look::chip(
                        look::ChipKind::File,
                        look::ChipSize::Regular,
                        "workspace.rs",
                    )))
                    .children(steer.map(super::chat::yours))
                    .child(super::chat::working("18.2s", None)),
            )
            .into_any_element()
    })
}

pub fn badge_reminder(location: client_ui::CardLocation) -> Undecided {
    super::approvals::review_at("Question", BADGE, location)
}

pub(super) fn failure(title: &'static str, message: &'static str, window: &Window, cx: &App) -> TranscriptCard {
    TranscriptCard {
        title: title.into(),
        icon: Lucide::CircleX,
        body: div().child(message),
        response: Response::Retry(
            crate::retry_controls(1).buttons(ControlSize::Regular, window, cx).into_any_element(),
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
