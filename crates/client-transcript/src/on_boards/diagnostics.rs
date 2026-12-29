//! Examples of events among the messages and the evidence under each line.
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};

use crate::call_line;
use crate::diagnostics::{self, TitleExample, copy, details, field};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticView {
    Hidden,
    Shown,
    Evidence,
    Reconnected,
    FirstTitle,
    SuppliedTitle,
    TitleKept,
    TitleDetails,
    TitlesChanged,
    TitleProblems,
}

fn line(
    at: &'static str,
    what: impl Into<SharedString>,
    note: impl Into<SharedString>,
    open: bool,
    window: &Window,
    cx: &App,
) -> Div {
    diagnostics::line(at, call_line(at, IconName::Activity, what).summary(note).open(open), window, cx)
}

fn failure(window: &Window, cx: &App) -> client_ui::on_boards::TranscriptCard {
    super::cards::failure(
        "The model's API refused the request",
        "Bad Request (HTTP 400). If it happens again, right-click the chat tab, choose Restart agent and try again.",
        window,
        cx,
    )
}

fn incident(view: DiagnosticView, window: &Window, cx: &App) -> Div {
    let prompt = super::yours("Can you check the build again?");
    let thread = v_flex().w_full().gap(Space::Medium).typeset(Type::Body, window);
    if view == DiagnosticView::Hidden {
        return thread.child(prompt).child(failure(window, cx));
    }
    let [dispatched, taken, refusal] = diagnostics::example_rows(view == DiagnosticView::Evidence, window, cx);
    let delivery = v_flex().gap(Space::XSmall).child(dispatched).child(taken);
    let failed = v_flex().gap(Space::Small).child(failure(window, cx)).child(refusal);
    thread.child(diagnostics::bar(|_| {}, window, cx)).child(prompt).child(delivery).child(failed).child(line(
        "09:55:08",
        "Agent restarted",
        "Run 8 · New access",
        false,
        window,
        cx,
    ))
}

fn recovery(window: &Window, cx: &App) -> Div {
    let attempts = [
        ("14:22:51 · Event 210", "Disconnected"),
        ("14:22:53 · Event 211", "Timed out"),
        ("14:22:58 · Event 212", "Timed out"),
        ("14:23:07 · Event 213", "Connected"),
    ];
    let rows = attempts.map(|(at, outcome)| field(at, outcome, cx));
    let log = v_flex().gap(Space::XSmall).children(rows);
    v_flex()
        .gap(Space::Small)
        .child(line("14:23:07", "Worker reconnected", "3 attempts · 16s", true, window, cx))
        .child(details(copy("copy"), "Worker", "Run 12 continued", log, window, cx))
}

fn reconnected(window: &Window, cx: &App) -> Div {
    v_flex()
        .gap(Space::Medium)
        .typeset(Type::Body, window)
        .child(diagnostics::bar(|_| {}, window, cx))
        .child(super::yours("Run the tests."))
        .child(recovery(window, cx))
        .child(line("14:23:08", "Prompt taken", "Reported 15s late", false, window, cx))
        .child(line("14:23:09", "Older worker", "Credential checks unavailable", false, window, cx))
        .child(call_line("tested", IconName::Terminal, "Ran").pill("cargo test"))
        .child("The tests passed.")
}

fn first_title(window: &Window, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap(Space::Small)
        .typeset(Type::Body, window)
        .child(diagnostics::bar(|_| {}, window, cx))
        .child(super::yours("Investigate https://github.com/example/project/issues/15"))
        .children(TitleExample::Initial.rows(window, cx))
}

fn kept(open: bool, window: &Window, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap(Space::Medium)
        .typeset(Type::Body, window)
        .child(diagnostics::bar(|_| {}, window, cx))
        .child(super::yours("Can you test the expired sign-in links?"))
        .child("All 12 sign-in tests passed, including the expired link case.")
        .child(
            v_flex()
                .gap(Space::XSmall)
                .child(line("10:14:22", "Turn ended", "Success", false, window, cx))
                .children(TitleExample::Kept { open }.rows(window, cx)),
        )
}

fn changed(window: &Window, cx: &App) -> Div {
    v_flex()
        .w_full()
        .typeset(Type::Body, window)
        .gap(Space::Small)
        .child(diagnostics::bar(|_| {}, window, cx))
        .child(line("10:27:10", "Turn ended", "Success", false, window, cx))
        .children(TitleExample::Changed.rows(window, cx))
}

fn problems(window: &Window, cx: &App) -> Div {
    v_flex().w_full().typeset(Type::Body, window).gap(Space::Small).children(TitleExample::Problems.rows(window, cx))
}

pub fn diagnostics(view: DiagnosticView) -> Undecided {
    Undecided::new(move |window, cx| match view {
        DiagnosticView::SuppliedTitle => v_flex()
            .w_full()
            .typeset(Type::Body, window)
            .children(TitleExample::Supplied { workspace: true }.rows(window, cx))
            .into_any_element(),
        DiagnosticView::FirstTitle => first_title(window, cx).into_any_element(),
        DiagnosticView::TitleKept | DiagnosticView::TitleDetails => {
            kept(view == DiagnosticView::TitleDetails, window, cx).into_any_element()
        }
        DiagnosticView::TitlesChanged => changed(window, cx).into_any_element(),
        DiagnosticView::TitleProblems => problems(window, cx).into_any_element(),
        DiagnosticView::Reconnected => reconnected(window, cx).into_any_element(),
        DiagnosticView::Hidden | DiagnosticView::Shown | DiagnosticView::Evidence => {
            incident(view, window, cx).into_any_element()
        }
    })
}
