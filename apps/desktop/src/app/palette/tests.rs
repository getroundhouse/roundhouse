use client_core::workspace_order::search::rank;
use protocol::fixtures;
use protocol::model::WorkspaceStatus;

#[test]
fn an_active_partial_match_beats_an_archived_exact_one_and_exact_beats_recent_within_each() {
    let mut partial = fixtures::workspace("sidebar-order");
    let mut exact = fixtures::workspace("oak");
    exact.branch = "sidebar".into();
    partial.created_at_ms = 8;
    let older = fixtures::workspace("the-sidebar");
    let score = |w: &protocol::model::Workspace| rank(w, None, "sidebar").unwrap();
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
    let workspace = fixtures::workspace("oak");
    let exact = rank(&workspace, Some("#184"), "#184").unwrap();
    assert_eq!(Some(exact), rank(&workspace, Some("#184"), "184"));
    assert!(exact < rank(&workspace, Some("#1840"), "184").unwrap());
}
