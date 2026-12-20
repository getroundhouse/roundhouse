use diagnostics::{Coverage, CoverageLevel, Entry, Fact, History, Launch};
use protocol::event::FailureKind;
use protocol::event::diagnostic::LoginSource;
use protocol::model::{RunId, Seq};

use super::window::{Filter, Position};
use super::*;

#[test]
fn workspace_sections_skip_chat_history() {
    let mut request = Selection::default();
    assert_eq!(request.requested(false).collect::<Vec<_>>(), Section::ALL);
    assert!(request.reads_history());
    let workspace = request.requested(true).collect::<Vec<_>>();
    assert_eq!(workspace, [Section::Hub, Section::Workspace, Section::Worker, Section::Resources]);
    request.sections = Some(workspace);
    assert!(!request.reads_history());
    request.sections = Some(vec![Section::Login, Section::Failure]);
    assert!(request.reads_history());
    assert_eq!(request.requested(true).count(), 0);
}

#[test]
fn a_failure_only_page_uses_the_hidden_supply_even_after_a_later_run_has_started() {
    let filter = Filter { kinds: vec!["request_failed".into()], ..Filter::default() };
    let mut window = Window::new(Seq::new(4), filter, Position::Latest, 1).unwrap();
    let launch = |expires_at_ms| Fact::AgentStarted {
        pid: 1,
        resumed: false,
        login: Some(Launch {
            source: LoginSource::HubChatgpt,
            expires_at_ms: Some(expires_at_ms),
            refresh_interval_ms: Some(300_000),
            coverage: Coverage {
                helper: CoverageLevel::Complete,
                delivery: CoverageLevel::Complete,
                replacement: CoverageLevel::Complete,
                ..Coverage::default()
            },
        }),
    };
    let failure = Fact::RequestFailed {
        failure_kind: FailureKind::Refused,
        http_status: Some(400),
        again: None,
        resets_at_ms: None,
    };
    let entry = |seq, run, fact| Entry::new(Seq::new(seq), Some(RunId::new(run)), 54_000, fact);
    let rows = [entry(1, 1, launch(12_000)), entry(2, 1, failure), entry(3, 2, launch(999_000))];
    let mut history = History::default();
    for row in rows {
        window.push(history.record(row).unwrap());
    }
    let page = super::page::page(&window.page(|_| true), &"chat".into(), &history, &|ms| format!("time-{ms}"));
    let failure = &page["events"][0];
    assert_eq!(failure["run"], "r1");
    assert_eq!(failure["data"]["http_status"], 400);
    assert_eq!(failure["derived"]["last_supply_seq"], 1);
    assert_eq!(failure["derived"]["expires_at"], "time-12000");
    assert_eq!(failure["derived"]["recorded_minus_expiry_ms"], 42000);
    assert!(page["coverage"].get("r2").is_none());
}
