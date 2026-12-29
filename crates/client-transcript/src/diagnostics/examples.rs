use ::diagnostics::{Entry, Fact, Source};
use gpui_kit::{App, Div, Window, div};
#[cfg(any(feature = "testing", test))]
use gpui_kit::{ParentElement as _, Styled as _, component::v_flex};
#[cfg(any(feature = "testing", test))]
use look::{Space, Type, Typeset as _};
use protocol::event::diagnostic::Report;

use super::row::DiagnosticRow;
#[cfg(any(feature = "testing", test))]
use super::{TitleExample, bar};

/// The same incident on the board and in the desktop gallery.
pub(crate) fn example_rows(expand_failure: bool, window: &Window, cx: &App) -> [Div; 3] {
    use ::diagnostics::{Coverage, CoverageLevel, History, Launch};
    use protocol::event::diagnostic::LoginSource;
    use protocol::event::{EventClock, FailureKind};
    use protocol::model::{RunId, Seq};

    let start = 9 * 60 * 60 * 1000;
    let expires = start + 54 * 60 * 1000;
    let run = Some(RunId::new(7));
    let login = Launch {
        source: LoginSource::HubChatgpt,
        refresh_interval_ms: Some(300_000),
        expires_at_ms: Some(expires),
        coverage: Coverage {
            helper: CoverageLevel::Complete,
            delivery: CoverageLevel::Complete,
            replacement: CoverageLevel::Complete,
            ..Coverage::default()
        },
    };
    let mut history = History::default();
    let launch = Fact::AgentStarted { pid: 1, resumed: false, login: Some(login) };
    history.record(Entry::new(Seq::new(801), run, start, launch));
    let prompt_seq = Seq::new(855);
    let failed = Fact::RequestFailed {
        failure_kind: FailureKind::Refused,
        http_status: Some(400),
        again: None,
        resets_at_ms: None,
    };
    [
        Entry::new(Seq::new(856), run, expires + 39_000, Fact::Report(Report::PromptDispatched { prompt_seq })),
        Entry::new(Seq::new(857), run, expires + 40_000, Fact::PromptTaken { prompt_seq }),
        Entry::new(Seq::new(858), run, expires + 42_000, failed),
    ]
    .map(|mut entry| {
        entry.timing = Some(protocol::event::EventTiming {
            occurred_at_ms: entry.at_ms - 200,
            clock: if entry.fact.source() == Source::Hub { EventClock::Hub } else { EventClock::Worker },
            replayed: false,
        });
        let Some(entry) = history.record(entry) else { return div() };
        let open = expand_failure && matches!(entry.fact, Fact::RequestFailed { .. });
        DiagnosticRow { chat: &"example".into(), entry: &entry, agent: Some("Codex"), open }.draw(
            None,
            |_| {},
            window,
            cx,
        )
    })
}

/// Event rows alone, at the width of the gallery window.
#[cfg(any(feature = "testing", test))]
pub fn diagnostic_examples(expand_failure: bool, window: &Window, cx: &App) -> Div {
    sheet(example_rows(expand_failure, window, cx), window, cx)
}

#[cfg(any(feature = "testing", test))]
pub fn title_diagnostic_examples(view: TitleExample, window: &Window, cx: &App) -> Div {
    sheet(view.rows(window, cx), window, cx)
}

#[cfg(any(feature = "testing", test))]
fn sheet(rows: impl IntoIterator<Item = Div>, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    v_flex()
        .size_full()
        .p(Space::Large)
        .gap(Space::Small)
        .bg(colors.pane)
        .text_color(colors.text)
        .typeset(Type::Body, window)
        .child(bar(|_| {}, window, cx))
        .children(rows)
}
