use protocol::event::diagnostic::{Completion, LoginExpiry, LoginSource, Renewal, Report, Route, Stage, SuppliedLogin};
use protocol::event::{EventBody, FailureKind, TurnOutcome};
use protocol::fixtures;
use protocol::model::{RunId, Seq};

use super::*;

#[test]
fn an_unknown_report_never_creates_a_marker() {
    let body = EventBody::Diagnostic { fact: Box::new(Report::Unknown) };
    assert!(Entry::recorded(&fixtures::event(Seq::FIRST, body)).is_none());
}

fn entry(seq: u64, run: u64, fact: Fact) -> Entry {
    Entry::new(Seq::new(seq), Some(RunId::new(run)), 54_000, fact)
}

fn launch(expires_at_ms: i64) -> Fact {
    Fact::AgentStarted {
        pid: 1,
        resumed: false,
        login: Some(Launch {
            source: LoginSource::HubChatgpt,
            refresh_interval_ms: Some(300_000),
            expires_at_ms: Some(expires_at_ms),
            coverage: Coverage {
                helper: CoverageLevel::Complete,
                delivery: CoverageLevel::Complete,
                replacement: CoverageLevel::Complete,
                ..Coverage::default()
            },
        }),
    }
}

fn refused() -> Fact {
    Fact::RequestFailed { failure_kind: FailureKind::Refused, http_status: Some(400), again: None, resets_at_ms: None }
}

#[test]
fn the_last_refusal_survives_restart_and_only_compares_with_access_from_its_own_run() {
    let mut history = History::default();
    history.record(entry(1, 7, launch(12_000)));
    history.record(entry(2, 7, refused()));
    history.record(entry(3, 7, refused()));
    history.record(entry(4, 8, launch(100_000)));
    let mut child = entry(5, 8, refused());
    child.subagent = true;
    history.record(child);
    let end = fixtures::event(Seq::new(6), fixtures::turn_ended(TurnOutcome::Success));
    history.record(Entry::recorded(&end).unwrap());
    let failed = history.failure().unwrap();
    assert_eq!(failed.entry.seq, Seq::new(3));
    assert_eq!(failed.previous_failure_seq, Some(Seq::new(2)));
    assert_eq!(failed.next_success_seq, Some(Seq::new(6)));
    assert_eq!(
        failed.entry.derived,
        Some(LoginExpiry {
            supplied_at_ms: 54_000,
            refresh_interval_ms: Some(300_000),
            last_supply_seq: Seq::FIRST,
            expires_at_ms: 12_000,
            recorded_minus_expiry_ms: 42_000
        })
    );
}

fn request(attempt: u32, route: Route) -> Fact {
    Fact::Report(Report::CredentialRequested { attempt, route, can_reuse: Some(true) })
}

fn reply(attempt: u32) -> Fact {
    supply_answer(attempt, u64::from(attempt) + 1, 55_000)
}

fn supply_answer(attempt: u32, supply: u64, expiry: i64) -> Fact {
    Fact::Report(Report::CredentialSupplied {
        attempt,
        supply,
        expires_at_ms: Some(expiry),
        resolution: Renewal::Reused,
        changed: true,
        elapsed_ms: 5,
    })
}

fn completed(attempt: u32, supply: u64, result: Completion) -> Fact {
    Fact::Report(Report::HelperCompleted { attempt, supply: Some(supply), stage: Stage::Write, result, elapsed_ms: 10 })
}

#[test]
fn hub_and_worker_reports_join_in_either_order_but_no_partial_attempt_explains_a_refusal() {
    let ask = request(1, Route::Hub);
    let sent = completed(1, 2, Completion::Sent);
    for facts in [[ask.clone(), reply(1), sent.clone()], [reply(1), ask.clone(), sent.clone()], [ask, sent, reply(1)]] {
        let mut h = History::default();
        h.record(entry(1, 1, launch(1000)));
        let [first, second, last] = facts;
        h.record(entry(2, 1, first));
        h.record(entry(3, 1, second));
        assert_eq!(h.record(entry(4, 1, refused())).unwrap().derived, None);
        let last = entry(5, 1, last);
        h.record(last.clone());
        assert_eq!(h.record(last), None);
        let comparison = h.record(entry(6, 1, refused())).unwrap().derived.unwrap();
        assert_eq!(comparison.recorded_minus_expiry_ms, -1_000);
        let login = h.login(RunId::new(1)).unwrap();
        assert_eq!(login.last_sent, login.last_supplied);
        assert_eq!(login.last_sent.unwrap().seq, comparison.last_supply_seq);
        assert_eq!((login.helper_calls(), login.replacement_requests()), (Some(1), Some(1)));
        assert_eq!(login.pending(), 0);
    }
}

#[test]
fn only_a_successful_write_replaces_the_last_delivery_and_allows_an_expiry_comparison() {
    for (result, delivered, comparison) in
        [(Completion::Sent, 3, Some(-1000)), (Completion::Failed, 1, None), (Completion::Unknown, 1, None)]
    {
        let mut h = History::default();
        for (seq, fact) in (1..).zip([
            launch(1234),
            request(1, Route::LaunchCache),
            completed(1, 1, Completion::Sent),
            request(2, Route::Hub),
            reply(2),
            completed(2, 3, result),
        ]) {
            h.record(entry(seq, 4, fact));
        }
        let login = h.login(RunId::new(4)).unwrap();
        assert_eq!(login.last_sent.unwrap().supply, delivered);
        assert_eq!(login.last_supplied.unwrap().supply, 3);
        let failure = h.record(entry(7, 4, refused())).unwrap();
        assert_eq!(failure.derived.map(|c| c.recorded_minus_expiry_ms), comparison);
    }
}

#[test]
fn an_older_worker_has_no_zero_count_and_a_replayed_failure_has_no_expiry_calculation() {
    let mut h = History::default();
    let mut start = launch(1234);
    if let Fact::AgentStarted { login: Some(login), .. } = &mut start {
        login.coverage.replacement = CoverageLevel::Unknown;
    }
    h.record(entry(1, 1, start));
    let login = h.login(RunId::new(1)).unwrap();
    assert_eq!(login.helper_calls(), Some(0));
    assert_eq!(login.replacement_requests(), None);
    let mut replayed = entry(2, 1, refused());
    replayed.timing = Some(protocol::event::EventTiming {
        occurred_at_ms: 200,
        clock: protocol::event::EventClock::Worker,
        replayed: true,
    });
    assert_eq!(h.record(replayed).unwrap().derived, None);
    h.gap(RunId::new(1));
    assert_eq!(h.login(RunId::new(1)).unwrap().helper_calls(), None);
    assert_eq!(h.record(entry(3, 1, refused())).unwrap().derived, None);
    h.record(entry(4, 2, Fact::AgentStarted { pid: 1, resumed: true, login: None }));
    assert_eq!(h.login(RunId::new(2)).unwrap().helper_calls(), None);
    assert_eq!(h.record(entry(5, 2, refused())).unwrap().derived, None);
}

#[test]
fn a_reported_gap_is_not_mistaken_for_continuous_credential_coverage() {
    let mut start = launch(12_000);
    if let Fact::AgentStarted { login: Some(login), .. } = &mut start {
        login.coverage.replacement = CoverageLevel::Partial;
    }
    let mut h = History::default();
    h.record(entry(1, 1, start));
    assert_eq!(h.record(entry(2, 1, refused())).unwrap().derived, None);
}

#[test]
fn a_delayed_launch_cannot_overwrite_a_replacement_on_the_same_run() {
    let mut h = History::default();
    h.record(entry(1, 1, request(1, Route::Hub)));
    h.record(entry(2, 1, reply(1)));
    h.record(entry(3, 1, completed(1, 2, Completion::Sent)));
    h.record(entry(4, 1, launch(12_000)));
    let login = h.login(RunId::new(1)).unwrap();
    assert_eq!(login.last_supplied.unwrap().supply, 2);
}

#[test]
fn a_confirmed_launch_failure_before_initialization_is_available_between_turns() {
    let mut h = History::default();
    let body = EventBody::AgentExited {
        reason: protocol::event::ExitReason::StartFailed,
        code: None,
        signal: None,
        stderr_tail: vec!["private".into()],
    };
    let failed = Entry::recorded(&fixtures::event(Seq::FIRST, body)).unwrap();
    h.record(failed.clone());
    h.record(entry(2, 1, launch(12_000)));
    assert_eq!(h.failure().unwrap().entry, failed);
}

#[test]
fn missing_credential_evidence_suppresses_expiry_comparisons() {
    for fact in [Report::HelperGap {}, Report::RecordingGap {}] {
        let body = EventBody::Diagnostic { fact: Box::new(fact) };
        let event = fixtures::event(Seq::new(2), body);
        let mut gap = Entry::recorded(&event).unwrap();
        gap.run = Some(RunId::new(7));
        let mut h = History::default();
        h.record(entry(1, 7, launch(1000)));
        h.record(gap);
        assert!(h.record(entry(3, 7, refused())).unwrap().derived.is_none());
        let login = h.login(RunId::new(7)).unwrap();
        assert_eq!(login.helper_calls(), None);
        assert_eq!(login.coverage.helper, CoverageLevel::Partial);
    }
}

#[test]
fn a_late_success_from_a_replaced_run_cannot_mark_the_new_run_recovered() {
    let mut h = History::default();
    h.record(entry(1, 1, launch(1000)));
    h.record(entry(2, 2, launch(2000)));
    h.record(entry(3, 2, refused()));
    let turn = fixtures::event(Seq::new(4), fixtures::turn_ended(TurnOutcome::Success));
    let fact = Entry::recorded(&turn).unwrap().fact;
    h.record(entry(4, 1, fact.clone()));
    assert!(h.failure().unwrap().next_success_seq.is_none());
    h.record(entry(5, 2, fact));
    assert_eq!(h.failure().unwrap().next_success_seq, Some(Seq::new(5)));
}

#[test]
fn a_missing_helper_report_after_a_hub_response_is_never_counted_as_zero_calls() {
    let mut h = History::default();
    h.record(entry(1, 1, launch(1000)));
    h.record(entry(2, 1, reply(1)));
    let login = h.login(RunId::new(1)).unwrap();
    assert_eq!(login.helper_calls(), None);
    assert_eq!(login.pending(), 1);
    assert!(h.record(entry(3, 1, refused())).unwrap().derived.is_none());
}

#[test]
fn the_login_path_and_each_runs_own_claims_determine_which_counts_can_be_zero() {
    use protocol::capability::account::CredentialRequests;
    use protocol::capability::{Capabilities, Claimed};
    let mut h = History::default();
    let mut claims = Capabilities::default();
    let mut start = |run, source, claims: &Capabilities| {
        let supplied = SuppliedLogin { source, expires_at_ms: None };
        let mut body = fixtures::started_claiming(claims.clone());
        let EventBody::AgentStarted { login, .. } = &mut body else { unreachable!() };
        *login = Some(supplied);
        let mut event = fixtures::event(Seq::new(run), body);
        event.run = Some(RunId::new(run));
        h.record(Entry::recorded(&event).unwrap());
    };
    start(1, LoginSource::HubChatgpt, &claims);
    claims.account.credential_requests = Some(CredentialRequests { refresh_interval_ms: Some(1234) });
    start(2, LoginSource::HubChatgpt, &claims);
    claims.account.credential_delivery = Some(Claimed {});
    start(3, LoginSource::HubChatgpt, &claims);
    start(4, LoginSource::Machine, &claims);
    let first = h.login(RunId::new(1)).unwrap();
    assert_eq!(first.helper_calls(), None);
    assert_eq!(first.coverage.helper, CoverageLevel::Unsupported);
    assert_eq!(first.replacement_requests(), Some(0));
    let second = h.login(RunId::new(2)).unwrap();
    assert_eq!(second.helper_calls(), Some(0));
    assert_eq!(second.coverage.delivery, CoverageLevel::Unsupported);
    assert_eq!(second.launch.unwrap().refresh_interval_ms, Some(1234));
    let third = h.login(RunId::new(3)).unwrap();
    assert_eq!(third.coverage.delivery, CoverageLevel::Complete);
    assert_eq!(third.helper_calls(), Some(0));
    let machine = h.login(RunId::new(4)).unwrap();
    assert_eq!(machine.helper_calls(), None);
    assert_eq!(machine.coverage.helper, CoverageLevel::NotApplicable);
    assert_eq!(machine.launch.unwrap().refresh_interval_ms, None);
    h.record(entry(5, 2, request(1, Route::LaunchCache)));
    assert_eq!(h.login(RunId::new(2)).unwrap().pending(), 0);
    h.record(entry(6, 3, Fact::Report(Report::HelperGap {})));
    let gap = h.login(RunId::new(3)).unwrap();
    assert_eq!(gap.helper_calls(), None);
    assert_eq!(gap.replacement_requests(), Some(0));
    assert_eq!(gap.coverage.delivery, CoverageLevel::Partial);
}

#[test]
fn a_gap_before_launch_does_not_disappear_or_make_a_machine_login_use_a_helper() {
    let mut h = History::default();
    h.record(entry(1, 1, Fact::Report(Report::HelperGap {})));
    h.record(entry(2, 1, launch(1234)));
    let login = h.login(RunId::new(1)).unwrap();
    assert_eq!(login.helper_calls(), None);
    assert_eq!(login.replacement_requests(), Some(0));
    let supplied = SuppliedLogin { source: LoginSource::Machine, expires_at_ms: None };
    let login = Some(Launch::for_run(supplied, None));
    h.record(entry(3, 2, Fact::AgentStarted { pid: 1, resumed: false, login }));
    h.record(entry(4, 2, Fact::Report(Report::RecordingGap {})));
    let coverage = h.login(RunId::new(2)).unwrap().coverage;
    assert_eq!(coverage.helper, CoverageLevel::NotApplicable);
    assert_eq!(coverage.replacement, CoverageLevel::NotApplicable);
}

#[test]
fn a_retried_ask_uses_only_the_acknowledged_answer_even_if_the_other_arrives_late() {
    let sent = completed(1, 873, Completion::Sent);
    let accepted = supply_answer(1, 873, 50_000);
    let other = supply_answer(1, 2, 70_000);
    for decisions in [
        [accepted.clone(), other.clone(), sent.clone()],
        [accepted.clone(), sent.clone(), other.clone()],
        [other.clone(), sent, accepted],
    ] {
        let mut h = History::default();
        h.record(entry(1, 1, launch(40_000)));
        h.record(entry(2, 1, request(1, Route::Hub)));
        for (seq, fact) in (3..).zip(decisions) {
            h.record(entry(seq, 1, fact));
        }
        let login = h.login(RunId::new(1)).unwrap();
        assert_eq!(login.pending(), 0);
        assert_eq!(login.replacement_requests(), Some(2));
        assert_eq!(login.last_sent.unwrap().supply, 873);
        assert_eq!(h.record(entry(6, 1, refused())).unwrap().derived.unwrap().expires_at_ms, 50_000);
    }
}

#[test]
fn an_unmatched_answer_cannot_explain_a_failure_and_a_timeout_closes_the_ask() {
    for (result, supply, pending) in [(Completion::Sent, Some(900), 1), (Completion::TimedOut, None, 0)] {
        let mut h = History::default();
        let done = Fact::Report(Report::HelperCompleted {
            attempt: 1,
            supply,
            stage: Stage::Request,
            result,
            elapsed_ms: 60_000,
        });
        for (seq, fact) in (1..).zip([launch(1234), request(1, Route::Hub), done, reply(1)]) {
            h.record(entry(seq, 1, fact));
        }
        let login = h.login(RunId::new(1)).unwrap();
        assert_eq!(login.pending(), pending);
        assert!(login.last_sent.is_none());
        assert_eq!(h.record(entry(5, 1, refused())).unwrap().derived, None);
    }
}

#[test]
fn the_hub_orders_the_record_while_replay_and_conflicting_clocks_limit_what_it_proves() {
    use protocol::event::{EventClock, EventTiming};

    let mut history = History::default();
    history.record(entry(1, 1, launch(10_000)));
    let worker = |seq, observed, replayed, body| {
        let mut event = fixtures::event(Seq::new(seq), body);
        event.run = Some(RunId::new(1));
        event.ts_ms = 11_000;
        event.timing = Some(EventTiming { occurred_at_ms: observed, clock: EventClock::Worker, replayed });
        Entry::recorded(&event).unwrap()
    };
    let failed = |seq, observed, replayed| worker(seq, observed, replayed, fixtures::request_failed("failed", None));
    let late = history.record(failed(2, 10_500, true)).unwrap();
    assert!(late.derived.is_none());
    assert_eq!(late.at_ms, 11_000);
    let copy = export::event(&late, |ms| ms.to_string());
    assert_eq!(copy["replayed"], true);
    assert_eq!(copy["occurred_at"], "10500");
    assert!(history.record(failed(3, 9_500, false)).unwrap().derived.is_none());
    assert!(history.record(failed(4, 11_500, false)).unwrap().derived.is_none());
    let live = history.record(failed(5, 10_500, false)).unwrap();
    assert_eq!(live.derived.unwrap().recorded_minus_expiry_ms, 1_000);

    let success = || fixtures::turn_ended(TurnOutcome::Success);
    history.record(worker(6, 9_000, true, success()));
    assert_eq!(history.failure().unwrap().next_success_seq, None);
    history.record(worker(7, 11_000, false, success()));
    assert_eq!(history.failure().unwrap().next_success_seq, Some(Seq::new(7)));
}
