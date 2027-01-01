use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use github::{FacetsRead, Rules, StackMembership};
use protocol::model::{ChecksRollup, GithubRepositoryName, IssueNumber, PrState, PullRequestLink, StackMember};

use super::GithubCache;
use super::kept::KEPT_FOR;
use super::tests::{facets, item, open, project, pull_request, summary_of};
use crate::store::columns::OneValue;
use crate::store::now_ms;

fn membership(entries: &[(u64, PrState)]) -> Arc<StackMembership> {
    let members = entries
        .iter()
        .map(|&(n, state)| {
            let pr = pull_request(n, 1);
            let said = pr.summary.said;
            StackMember {
                number: pr.number,
                title: said.about.title,
                url: said.about.url,
                head: said.head,
                base: said.base,
                rollup: None,
                state: Some(state),
            }
        })
        .collect();
    Arc::new(StackMembership { id: "one".into(), members })
}

fn keep_stack(cache: &GithubCache, stack: &Arc<StackMembership>, selected: &[u64], read_at_ms: i64) {
    let mut summaries = Vec::new();
    let reads = selected
        .iter()
        .map(|&n| {
            let mut pr = pull_request(n, read_at_ms);
            let number = pr.number;
            pr.summary.said.state = stack.members.iter().find(|m| m.number == number).unwrap().state.unwrap();
            summaries.push((item(n), Ok(Some(summary_of(&pr)))));
            let mut facets = facets(&pr);
            facets.membership = Some(stack.clone());
            facets.stack.dependencies = github::open_below(number, stack.members.iter().map(|m| (m.number, m.state)));
            FacetsRead { repository: project(), number, facets, read_at_ms }
        })
        .collect();
    cache.keep_read(None, summaries, read_at_ms, reads, Vec::new());
}

fn memberships(path: &Path) -> i64 {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row("SELECT count(*) FROM facets WHERE facet = 'membership'", [], OneValue::read).unwrap()
}

#[test]
fn the_confirmed_summary_wins_over_the_earlier_stack_page_in_the_same_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    let mut changes = cache.changes();
    let mut stack = membership(&[(3, PrState::Open), (7, PrState::Open)]);
    Arc::make_mut(&mut stack).members[1].title = "Before confirmation".into();
    keep_stack(&cache, &stack, &[7], now_ms());

    let seven = cache.pull_request(&item(7)).unwrap();
    assert_eq!(seven.said().about.title, "Change 7");
    assert_eq!(seven.stack_said().unwrap().members.as_ref().unwrap()[1].title, seven.said().about.title);
    let update = changes.try_recv().unwrap();
    assert_eq!(update.kept.len(), 1);
    assert!(update.kept.contains(&item(7)));
    assert!(changes.is_empty());
    drop(cache);
    assert_eq!(open(&path).pull_request(&item(7)).unwrap(), seven);
}

#[test]
fn a_stack_is_kept_once_and_follows_only_get_open_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    let now = now_ms();
    let stack = membership(&[
        (1, PrState::Closed),
        (2, PrState::Merged),
        (3, PrState::Open),
        (7, PrState::Open),
        (9, PrState::Open),
    ]);
    cache.keep_rules(vec![(project(), "main".into(), Rules::default())], now);
    keep_stack(&cache, &stack, &[3, 7], now);
    assert_eq!(memberships(&path), 1);
    let row: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT said FROM facets WHERE facet = 'membership'", [], OneValue::read)
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&row).unwrap(),
        serde_json::json!({"destination": "main", "numbers": [1, 2, 3, 7, 9]})
    );
    let mut fork = facets(&pull_request(3, now));
    fork.membership = Some(membership(&[(3, PrState::Open)]));
    let repository = GithubRepositoryName::named("example/fork");
    let number = stack.members[2].number;
    cache.keep_read(
        None,
        Vec::new(),
        now,
        vec![FacetsRead { repository, number, facets: fork, read_at_ms: now }],
        Vec::new(),
    );
    assert_eq!(memberships(&path), 2);
    drop(cache);

    let cache = open(&path);
    let three = cache.pull_request(&item(3)).unwrap();
    let seven = cache.fresh_pull_request(&item(7), Duration::MAX, Duration::MAX).unwrap();
    let follow = cache.pull_request_without_members(&item(7)).unwrap();

    assert_eq!(three.stack_said().unwrap().members.as_ref(), Some(&stack.members));
    assert_eq!(seven.stack_said().unwrap().members.as_ref(), Some(&stack.members));
    assert_eq!(seven.stack_said().unwrap().dependencies, [three.number]);
    assert_eq!(follow.stack_said().unwrap().dependencies, [three.number]);
    assert_eq!(follow.stack_said().unwrap().members, None);

    cache.age(KEPT_FOR);
    cache.pull_request(&item(7)).unwrap();
    cache.keep(Vec::new(), now);
    assert_eq!(memberships(&path), 1);
    assert!(cache.pull_request(&item(3)).is_none());
    assert_eq!(cache.pull_request(&item(7)).unwrap().stack_said(), seven.stack_said());
    cache.age(KEPT_FOR);
    cache.keep(Vec::new(), now);
    assert_eq!(memberships(&path), 0);
}

#[test]
fn a_late_read_of_another_member_cannot_restore_a_dependency_or_a_removed_member() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    let now = now_ms();
    let link = PullRequestLink {
        review: None,
        repository: project(),
        number: IssueNumber::try_from(7).unwrap(),
        url: pull_request(7, now).said().about.url.clone(),
    };
    cache.keep_rules(vec![(project(), "main".into(), Rules::default())], now);
    let before = membership(&[(3, PrState::Open), (7, PrState::Open)]);
    let merged = membership(&[(3, PrState::Merged), (7, PrState::Open)]);
    keep_stack(&cache, &merged, &[3], now);
    keep_stack(&cache, &before, &[7], now - 1);
    drop(cache);

    let cache = open(&path);
    let seven = cache.pull_request(&item(7)).unwrap();
    assert_eq!(seven.stack_said().unwrap().members.as_ref(), Some(&merged.members));
    assert!(seven.stack_said().unwrap().dependencies.is_empty());
    assert!(cache.has_details(&link));

    let mut pushed = merged.clone();
    Arc::make_mut(&mut pushed).members[1].head = "pushed".into();
    keep_stack(&cache, &pushed, &[3], now + 1);
    assert!(!cache.has_details(&link));
    let seven = cache.pull_request(&item(7)).unwrap();
    assert_eq!(seven.said().head.as_str(), "pushed");
    assert!(seven.checks.is_none());
    assert_eq!(seven.stack_said().unwrap().members.as_ref(), Some(&pushed.members));

    let removed = membership(&[(3, PrState::Merged)]);
    keep_stack(&cache, &removed, &[3], now + 2);
    keep_stack(&cache, &before, &[7], now);
    assert!(!cache.has_details(&link));
    assert!(cache.pull_request(&item(7)).unwrap().stack.is_none());
    assert!(cache.pull_request_without_members(&item(7)).unwrap().stack.is_none());
    assert!(cache.fresh_pull_request(&item(7), Duration::MAX, Duration::MAX).is_none());
    drop(cache);
    assert!(!open(&path).has_details(&link));
}

#[test]
fn a_new_commit_keeps_the_stack_and_invalidates_only_results_for_the_old_commits() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    let now = now_ms();
    let both = membership(&[(3, PrState::Open), (7, PrState::Open)]);
    keep_stack(&cache, &both, &[7], now);
    let before = cache.pull_request(&item(7)).unwrap();
    assert_eq!(before.stack_said().unwrap().linear, Some(true));
    assert!(before.checks.is_some());

    let mut seven = pull_request(7, now + 1);
    seven.summary.said.base = "new-base".into();
    cache.keep(vec![(item(7), Ok(Some(summary_of(&seven))))], now + 1);
    let rebased = cache.pull_request(&item(7)).unwrap();
    assert_eq!(rebased.stack_said().unwrap().linear, None);
    assert_eq!(rebased.checks, before.checks);
    assert_eq!(rebased.stack_said().unwrap().members.as_ref().unwrap()[1].base, seven.said().base);

    let mut seven = pull_request(7, now + 2);
    seven.summary.said.head = "new-head".into();
    cache.keep(vec![(item(7), Ok(Some(summary_of(&seven))))], now + 2);
    let pushed = cache.pull_request(&item(7)).unwrap();
    assert_eq!(pushed.stack_said().unwrap().linear, None);
    assert!(pushed.checks.is_none());
    assert_eq!(pushed.stack_said().unwrap().members.as_ref().unwrap()[1].head, seven.said().head);
}

#[test]
fn a_summary_alone_can_merge_a_pull_request_without_losing_the_stack() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    let now = now_ms();
    let both = membership(&[(3, PrState::Open), (7, PrState::Open)]);
    keep_stack(&cache, &both, &[7], now);
    let mut three = pull_request(3, now + 2);
    three.summary.said.state = PrState::Merged;
    three.summary.said.about.title = "Renamed".into();
    three.summary.said.rollup = Some(ChecksRollup::Passed);
    let mut seven = pull_request(7, now + 2);
    seven.summary.said.state = PrState::Merged;

    cache.keep(vec![(item(7), Ok(Some(summary_of(&seven)))), (item(3), Ok(Some(summary_of(&three))))], now + 2);
    let merged = cache.pull_request(&item(7)).unwrap();
    let stack = merged.stack_said().expect("the merge leaves both PRs in the stack");
    let members = stack.members.as_ref().unwrap();
    assert_eq!(members[1].state, Some(PrState::Merged));
    assert_eq!(members[0].state, Some(PrState::Merged));
    assert_eq!(members[0].title, "Renamed");
    assert_eq!(members[0].rollup, Some(ChecksRollup::Passed));
    assert!(stack.dependencies.is_empty());
    assert!(cache.pull_request_without_members(&item(7)).unwrap().stack_said().unwrap().dependencies.is_empty());

    keep_stack(&cache, &both, &[3], now + 1);
    drop(cache);
    assert_eq!(open(&path).pull_request(&item(7)).unwrap().stack_said(), Some(stack));
}

#[test]
fn a_stack_refreshes_only_the_fields_it_read_even_when_the_full_read_finishes_later() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    let now = now_ms();
    let merged = membership(&[(3, PrState::Merged), (7, PrState::Open)]);
    keep_stack(&cache, &merged, &[7], now);
    assert!(cache.summary_kept(&item(3)).is_none());
    let mut three = pull_request(3, now - 100);
    three.summary.said.about.body = "Description".into();

    cache.keep(vec![(item(3), Ok(Some(summary_of(&three))))], now - 100);
    let known = cache.pull_request(&item(3)).unwrap();
    assert_eq!(known.said().state, PrState::Merged);
    assert_eq!(known.said().about.body, "Description");
    assert_eq!(known.summary.read_at_ms, now - 100);
    drop(cache);

    let cache = open(&path);
    assert_eq!(cache.pull_request(&item(3)).unwrap(), known);
    let reopened = membership(&[(3, PrState::Open), (7, PrState::Open)]);
    keep_stack(&cache, &reopened, &[7], now + 1);
    drop(cache);

    let cache = open(&path);
    let known = cache.pull_request(&item(3)).unwrap();
    assert_eq!(known.said().state, PrState::Open);
    assert_eq!(known.said().about.body, "Description");
    assert_eq!(known.summary.read_at_ms, now - 100);
    let followed = cache.pull_request_without_members(&item(7)).unwrap();
    assert_eq!(followed.stack_said().unwrap().dependencies, [three.number]);
}
