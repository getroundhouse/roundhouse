use client_core::Hub;
use gpui_kit::{AppContext as _, Entity, TestAppContext};
use protocol::client::{ApiError, ErrorCode, Outcome};
use protocol::comparison::{Compared, DiffRange};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, FileDiff, FileDiffBody, LineCounts, Observed,
};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{Diffed, Review};
use crate::stand_in::{self, Call};

fn review(cx: &mut TestAppContext) -> (Entity<Review>, UnboundedReceiver<Call>) {
    let (connection, calls) = stand_in::connection();
    let hub = Hub::caught_up_on(&connection);
    let review = cx.new(|cx| Review::new(hub, "w".into(), vec![], true, cx));
    (review, calls)
}

fn summary(base: &str, added: u64) -> ChangeSummary {
    let file = ChangedFile {
        path: "file".into(),
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added, removed: 1 }),
        version: None,
        from: None,
        name_not_utf8: false,
    };
    ChangeSummary::new(base.into(), vec![file])
}

fn range(tip: Option<&str>) -> DiffRange {
    DiffRange { base: "main".into(), tip: tip.map(CommitId::from) }
}

fn compared(tip: Option<&str>, added: u64) -> Outcome<Compared> {
    Outcome::Response(Compared { summary: summary("resolved", added), tip: tip.map(CommitId::from) })
}

fn patch(text: &str, next_line: Option<u32>) -> Outcome<FileDiff> {
    Outcome::Response(FileDiff {
        base_commit: "resolved".into(),
        version: None,
        body: FileDiffBody::Patch { patch: text.into(), next_line },
    })
}

#[gpui_kit::test]
fn only_a_custom_worktree_comparison_reads_on_change_and_returning_uses_the_latest_watch(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    let watched = |n| Observed::Current { value: summary("default", n) };
    review.update(cx, |r, cx| {
        r.take_summary(Some(&watched(1)), cx);
        r.refresh(cx);
        assert_eq!(r.totals(), (1, 1));
        assert!(calls.is_empty());
        r.compare(Some(range(None)), cx);
        assert!(r.listing().is_none());
    });
    let first = calls.try_recv().unwrap();

    review.update(cx, |r, cx| {
        r.take_summary(Some(&watched(2)), cx);
        r.take_summary(Some(&watched(2)), cx);
        r.refresh(cx);
    });
    cx.run_until_parked();
    assert!(first.is_cancelled());
    let latest = calls.try_recv().unwrap();
    assert!(calls.is_empty());
    latest.answer(Ok(compared(None, 5)));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        assert_eq!(r.listing().unwrap().rows[0].added, 5);
        assert_eq!(r.totals(), (5, 1));
        assert_eq!(r.base_commit(), Some(&"resolved".into()));
        r.take_summary(Some(&watched(3)), cx);
        assert_eq!(r.totals(), (5, 1));
        calls.try_recv().unwrap().answer(Ok(compared(None, 6)));
        r.compare(None, cx);
    });

    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.comparison(), None);
        assert_eq!(r.base_commit(), Some(&"default".into()));
        assert_eq!(r.listing().unwrap().rows[0].added, 3);
    });
    assert!(calls.is_empty());
}

#[gpui_kit::test]
fn a_historical_patch_uses_all_pages_and_switching_commits_discards_a_buffered_file_reply(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    review.update(cx, |r, cx| r.compare(Some(range(Some("first"))), cx));
    calls.try_recv().unwrap().answer(Ok(compared(Some("first"), 1)));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        r.take_summary(Some(&Observed::Current { value: summary("default", 3) }), cx);
        r.refresh(cx);
        assert!(calls.is_empty());
        r.show_diff_of(Some(r.listing().unwrap().rows[0].entry()), cx);
    });
    cx.run_until_parked();
    let first = calls.try_recv().unwrap();
    review.update(cx, |r, cx| {
        first.answer(Ok(patch("--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+first\n", None)));
        r.compare(Some(range(Some("next"))), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.diffed(), Diffed::Loading);
        assert_eq!(r.tip_commit(), None);
    });

    calls.try_recv().unwrap().answer(Ok(compared(Some("resolved-tip"), 1)));
    cx.run_until_parked();
    calls.try_recv().unwrap().answer(Ok(patch("diff --git a/file b/file\n--- a/file\n+++ b/file\n", Some(3))));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.diffed(), Diffed::Loading));
    calls.try_recv().unwrap().answer(Ok(patch("@@ -1 +1 @@\n-old\n+next\n", None)));
    cx.run_until_parked();

    review.read_with(cx, |r, _| {
        assert_eq!(r.tip_commit(), Some(&"resolved-tip".into()));
        let (file, base) = r.file_against().unwrap();
        assert_eq!(*base, CommitId::from("resolved"));
        assert_eq!(file.hunks()[0].lines()[1].text.as_ref(), "next");
    });
    assert!(calls.is_empty());
}

#[gpui_kit::test]
fn a_failed_comparison_can_be_retried_and_a_reconnect_rejects_the_old_answer(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    review.update(cx, |r, cx| {
        r.set_worktree_readable(false, cx);
        r.compare(Some(range(None)), cx);
        assert!(calls.is_empty());
        r.set_worktree_readable(true, cx);
    });
    let failed = Outcome::<Compared>::Error(ApiError::new(ErrorCode::NotFound, "No such base"));
    calls.try_recv().unwrap().answer(Ok(failed));
    cx.run_until_parked();
    let (next, mut later) = stand_in::connection();

    review.update(cx, |r, cx| {
        assert!(r.comparison_error().unwrap().contains("No such base"));
        assert!(!r.has_no_changes());
        r.refresh(cx);
        assert!(r.comparison_error().is_none());
        assert!(r.summary_unknown());
        calls.try_recv().unwrap().answer(Ok(compared(None, 1)));
        r.hub.carry_on_to(&next);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.listing().is_none()));
    later.try_recv().unwrap().answer(Ok(compared(None, 2)));
    cx.run_until_parked();

    review.read_with(cx, |r, _| {
        assert!(r.comparison_error().is_none());
        assert_eq!(r.totals(), (2, 1));
    });
    assert!(calls.is_empty() && later.is_empty());
}

#[gpui_kit::test]
fn a_new_worktree_version_replaces_the_open_files_pending_read(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    let version = |n: u64| {
        let mut summary = summary("resolved", n);
        summary.files[0].version = Some(n.to_string().into());
        Outcome::Response(Compared { summary, tip: None })
    };
    review.update(cx, |r, cx| r.compare(Some(range(None)), cx));
    calls.try_recv().unwrap().answer(Ok(version(1)));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.show_diff_of(Some(r.listing().unwrap().rows[0].entry()), cx));
    cx.run_until_parked();
    let file = calls.try_recv().unwrap();

    for n in [1, 2] {
        let watch = Observed::Current { value: summary("default", n) };
        review.update(cx, |r, cx| r.take_summary(Some(&watch), cx));
        calls.try_recv().unwrap().answer(Ok(version(n)));
        cx.run_until_parked();

        assert_eq!(file.is_cancelled(), n == 2);
    }
    calls.try_recv().unwrap().answer(Ok(patch("--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+second\n", None)));
    cx.run_until_parked();

    review.read_with(cx, |r, _| {
        assert_eq!(r.file().unwrap().hunks()[0].lines()[1].text.as_ref(), "second");
    });
    assert!(calls.is_empty());
}

#[gpui_kit::test]
fn reconnecting_with_a_file_open_reads_it_on_the_new_connection_even_if_the_list_is_identical(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    review.update(cx, |r, cx| r.compare(Some(range(Some("tip"))), cx));
    calls.try_recv().unwrap().answer(Ok(compared(Some("tip"), 1)));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.show_diff_of(Some(r.listing().unwrap().rows[0].entry()), cx));
    cx.run_until_parked();
    let file = calls.try_recv().unwrap();
    let (next, mut later) = stand_in::connection();

    review.update(cx, |r, cx| {
        file.answer(Ok(patch("--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+first\n", None)));
        r.hub.carry_on_to(&next);
        r.refresh(cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.diffed(), Diffed::Loading));
    later.try_recv().unwrap().answer(Ok(compared(Some("tip"), 1)));
    cx.run_until_parked();
    later.try_recv().unwrap().answer(Ok(patch("--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+next\n", None)));
    cx.run_until_parked();

    review.read_with(cx, |r, _| assert_eq!(r.file().unwrap().hunks()[0].lines()[1].text.as_ref(), "next"));
    assert!(calls.is_empty() && later.is_empty());
}

#[gpui_kit::test]
fn updating_a_branch_replaces_even_a_pending_comparison_against_a_commit(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    review.update(cx, Review::refresh_after_base_change);
    assert!(calls.is_empty());
    review.update(cx, |r, cx| r.compare(Some(range(Some("tip"))), cx));
    calls.try_recv().unwrap().answer(Ok(compared(Some("tip"), 1)));
    cx.run_until_parked();

    review.update(cx, Review::refresh_after_base_change);
    let pending = calls.try_recv().unwrap();
    review.update(cx, Review::refresh_after_base_change);
    cx.run_until_parked();
    assert!(pending.is_cancelled());
    let next = Compared { summary: summary("new-base", 2), tip: Some("tip".into()) };
    calls.try_recv().unwrap().answer(Ok(Outcome::Response(next)));
    cx.run_until_parked();

    review.read_with(cx, |r, _| {
        assert_eq!(r.base_commit(), Some(&"new-base".into()));
        assert_eq!(r.tip_commit(), Some(&"tip".into()));
        assert_eq!(r.totals(), (2, 1));
    });
    assert!(calls.is_empty());
}

#[gpui_kit::test]
fn unsupported_on_a_compared_file_returns_to_the_watch_for_this_connection(cx: &mut TestAppContext) {
    let (review, mut calls) = review(cx);
    review.update(cx, |r, cx| {
        r.take_summary(Some(&Observed::Current { value: summary("default", 3) }), cx);
        r.compare(Some(range(Some("tip"))), cx);
    });
    calls.try_recv().unwrap().answer(Ok(compared(Some("tip"), 5)));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        let file = r.listing().unwrap().rows[0].entry();
        r.show_diff_of(Some(file), cx);
    });
    cx.run_until_parked();
    calls.try_recv().unwrap().answer(Err::<Outcome<FileDiff>, _>(rrpc::Error::Unsupported));
    cx.run_until_parked();
    let (next, _) = stand_in::connection();
    review.read_with(cx, |r, _| {
        assert!(r.unsupported());
        assert_eq!(r.comparison(), None);
        assert_eq!(r.totals(), (3, 1));
        r.hub.carry_on_to(&next);
        assert!(!r.unsupported());
    });
}
