use ::diagnostics::{Coverage, CoverageLevel, Entry, Fact, History, Launch};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, IntoElement, Render, TestAppContext, Window};
use protocol::event::diagnostic::{LoginSource, Report};
use protocol::find::Needle;
use protocol::fixtures;
use protocol::model::{RunId, Seq};

use super::row::{DiagnosticRow, source, summary, title, values};
use crate::find::{FindLook, Part};
use crate::item_key::ItemKey;
use crate::reveal::Reveal;

#[test]
fn a_failure_with_no_recorded_agent_never_names_the_current_agent() {
    let model = crate::transcript::Model { agent: Some("Current agent".into()), ..crate::transcript::Model::default() };
    let event = fixtures::event(Seq::FIRST, fixtures::request_failed("private", None));
    let entry = Entry::recorded(&event).unwrap();
    assert_eq!(source(&entry, model.recorded_agent(&event)), "Agent");
}

fn failure() -> Entry {
    let mut history = History::default();
    let run = Some(RunId::new(7));
    let launch = Launch {
        source: LoginSource::HubChatgpt,
        expires_at_ms: Some(12_000),
        refresh_interval_ms: Some(300_000),
        coverage: Coverage {
            helper: CoverageLevel::Complete,
            delivery: CoverageLevel::Complete,
            replacement: CoverageLevel::Complete,
            ..Coverage::default()
        },
    };
    history.record(Entry::new(
        Seq::new(801),
        run,
        0,
        Fact::AgentStarted { pid: 1, resumed: false, login: Some(launch) },
    ));
    let mut event = fixtures::event(Seq::new(858), fixtures::request_failed("private model error", None));
    let protocol::event::EventBody::RequestFailed { failure, .. } = &mut event.body else { panic!() };
    failure.http_status = Some(400);
    event.run = run;
    event.ts_ms = 54_000;
    event.raw = Some("private token".into());
    history.record(Entry::recorded(&event).unwrap()).unwrap()
}

struct Example {
    entry: Entry,
    open: bool,
    find: FindLook,
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let row = DiagnosticRow {
            entry: &self.entry,
            chat: &"chat".into(),
            agent: Some("Codex"),
            open: self.open,
            find: &self.find,
        };
        row.draw(
            move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.open = !this.open;
                    cx.notify();
                });
            },
            window,
            cx,
        )
    }
}

#[gpui_kit::test]
fn the_failure_line_and_its_copy_use_the_same_reference_and_expiry_as_the_agent(cx: &mut TestAppContext) {
    let row = failure();
    assert_eq!(title(&row), "HTTP 400");
    assert_eq!(source(&row, Some("Codex")), "Codex · Run 7");
    assert_eq!(summary(&row, None), "Recorded 42s after expiry");
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        let needle = Needle::new("expiry").unwrap();
        let find = FindLook::new(Some(needle), None, Reveal::default(), look::colors(cx));
        Example { entry: row, open: false, find }
    });
    cx.run_until_parked();
    let found = view.read_with(cx, |view, _| view.find.drawn());
    assert!(found.contains(&((ItemKey::Diagnostic(Seq::new(858)), Part::Summary), 1)));
    let click = |cx: &mut gpui_kit::VisualTestContext, id: &'static str| {
        cx.update(|window, cx| window.click(id, cx));
        cx.run_until_parked();
    };
    let closed =
        |cx: &mut gpui_kit::VisualTestContext| cx.update(|window, _| window.try_find("copy-diagnostic-858").is_none());
    assert!(closed(cx));
    click(cx, "diagnostic-858");
    click(cx, "copy-diagnostic-858");
    let text = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    let copy: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(copy["chat"], "roundhouse://chat/chat");
    assert_eq!(copy["seq"], 858);
    assert_eq!(copy["data"]["http_status"], 400);
    assert_eq!(copy["derived"]["last_supply_seq"], 801);
    assert!(!text.contains("private"));
    click(cx, "diagnostic-858");
    assert!(closed(cx));
}

#[test]
fn expanded_fields_keep_the_block_number_and_skip_missing_details() {
    use ::diagnostics::{Block, Command, CommandEnd};
    let fact = Fact::AgentUser {
        blocks: vec![Block::Result {
            index: 9,
            denied: false,
            is_error: true,
            command: Some(Command { ended: CommandEnd::TimedOut, exit_code: None, took_ms: Some(123) }),
        }],
    };
    let mut lines = Vec::new();
    values("", fact.attributes(), &|_| unreachable!(), &mut |label, text| {
        lines.push(format!("{label} {text}"));
    });
    assert_eq!(
        lines,
        [
            "Blocks 1 command ended timed out",
            "Blocks 1 command took ms 123",
            "Blocks 1 denied false",
            "Blocks 1 index 9",
            "Blocks 1 is error true",
            "Blocks 1 kind result",
        ]
    );
}

#[test]
fn only_timestamps_use_the_local_clock() {
    let fact = Fact::Report(Report::CredentialSupplied {
        attempt: 1,
        supply: 2,
        expires_at_ms: Some(1000),
        elapsed_ms: 15,
        changed: true,
        resolution: protocol::event::diagnostic::Renewal::Renewed,
    });
    let mut lines = Vec::new();
    values("", fact.attributes(), &|at| format!("local {at}"), &mut |label, text| {
        lines.push(format!("{label} {text}"));
    });
    assert_eq!(
        lines,
        ["Attempt 1", "Changed true", "Elapsed ms 15", "Expires at local 1000", "Resolution renewed", "Supply 2",]
    );
}
