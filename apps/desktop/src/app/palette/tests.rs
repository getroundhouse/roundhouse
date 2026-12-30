use client_core::workspace_order::search::rank;
use protocol::fixtures;
use protocol::model::WorkspaceStatus;

#[test]
fn an_active_partial_match_beats_an_archived_exact_one_and_exact_beats_recent_within_each() {
    let mut partial = fixtures::workspace_row("sidebar-order");
    let mut exact = fixtures::workspace_row("oak");
    exact.branch = "sidebar".into();
    partial.created_at_ms = 8;
    let older = fixtures::workspace_row("the-sidebar");
    let score = |w: &protocol::client::chat_lists::WorkspaceRow| rank(w, None, "sidebar").unwrap();
    assert!(score(&partial) < score(&older));
    assert!(score(&exact) < score(&partial));
    exact.status = WorkspaceStatus::Archived;
    assert!(score(&partial) < score(&exact));
    partial.status = WorkspaceStatus::Archived;
    assert!(score(&exact) < score(&partial));
    assert_eq!(rank(&partial, None, "maple"), None);
}

#[test]
fn numbers_with_or_without_a_hash_find_the_same_pull_request() {
    let workspace = fixtures::workspace_row("oak");
    let exact = rank(&workspace, Some("#184"), "#184").unwrap();
    assert_eq!(Some(exact), rank(&workspace, Some("#184"), "184"));
    assert!(exact < rank(&workspace, Some("#1840"), "184").unwrap());
}

#[test]
fn stepping_wraps_at_the_current_count_and_comes_back_from_past_the_end() {
    use super::search::step;
    let next = |offset, count| step(offset, count, true);
    let previous = |offset, count| step(offset, count, false);
    assert_eq!((next(0, 3), next(2, 3), previous(0, 3), previous(2, 3)), (Some(1), Some(0), Some(2), Some(1)));
    assert_eq!((next(0, 1), previous(0, 1), next(0, 0), previous(4, 0)), (None, None, None, None));
    // The workspace had five matches when the fifth was previewed, and has two now.
    assert_eq!((next(4, 2), previous(4, 2), next(1, 1), previous(1, 1)), (Some(0), Some(1), Some(0), Some(0)));
}
