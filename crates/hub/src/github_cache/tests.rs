use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use github::{Checks, FacetsRead, PullFacets, Rules};
use protocol::model::{
    About, BranchName, GithubRepositoryName, Issue, IssueNumber, IssueState, IssueSummary, PrState, PullRequest,
    PullRequestLink, Read, Reference, ReferenceRead,
};

use super::file::VERSION;
use super::kept::KEPT_FOR;
use super::{GithubCache, Item};
use crate::cache_file::CacheFile;
use crate::store::columns::OneValue;
use crate::store::now_ms;

fn issue(n: u64) -> Reference {
    let about = About {
        url: format!("https://github.com/example/project/issues/{n}"),
        title: format!("Issue {n}"),
        author: Some("ada".into()),
        opened_at_ms: 1,
        comments: 0,
        labels: Vec::new(),
        body: String::new(),
    };
    Reference::Issue(Issue {
        repository: project(),
        number: IssueNumber::try_from(n).unwrap(),
        summary: Read { said: IssueSummary { about, state: IssueState::Open }, read_at_ms: 1 },
    })
}

pub(super) fn project() -> GithubRepositoryName {
    GithubRepositoryName::named("example/project")
}

pub(super) fn pull_request(n: u64, read_at_ms: i64) -> PullRequest {
    let mut pull_request = protocol::fixtures::pull_request(n);
    pull_request.summary.read_at_ms = read_at_ms;
    for read_at in [
        pull_request.history.as_mut().map(|read| &mut read.read_at_ms),
        pull_request.stack.as_mut().map(|read| &mut read.read_at_ms),
    ]
    .into_iter()
    .flatten()
    {
        *read_at = read_at_ms;
    }
    pull_request.checks = None;
    pull_request
}

pub(super) fn summary_of(pull_request: &PullRequest) -> Reference {
    Reference::PullRequest(PullRequest { history: None, stack: None, checks: None, ..pull_request.clone() })
}

pub(super) fn facets(pull_request: &PullRequest) -> PullFacets {
    let summary = pull_request.said().clone();
    let checks = Checks { head: summary.head.clone(), revision: Some(summary.head.clone()), reported: Vec::new() };
    PullFacets {
        summary,
        history: pull_request.history_said().unwrap().clone(),
        stack: pull_request.stack_said().unwrap().clone(),
        membership: None,
        checks,
    }
}

fn keep_pull(cache: &GithubCache, pull_request: &PullRequest) {
    let read_at_ms = pull_request.summary.read_at_ms;
    let item = item(pull_request.number.get());
    let read = vec![(item, Ok(Some(summary_of(pull_request))))];
    let (number, facets) = (pull_request.number, facets(pull_request));
    cache.keep_read(
        None,
        read,
        read_at_ms,
        vec![FacetsRead { repository: project(), number, facets, read_at_ms }],
        Vec::new(),
    );
}

fn given(pull_request: &PullRequest) -> PullRequest {
    let revision = Some(pull_request.said().head.clone());
    let said = protocol::model::Checks { revision, requirements_known: true, checks: Vec::new() };
    PullRequest { checks: Some(Read { said, read_at_ms: pull_request.summary.read_at_ms }), ..pull_request.clone() }
}

pub(super) fn item(n: u64) -> Item {
    Item::new(&GithubRepositoryName::named("Example/Project"), IssueNumber::try_from(n).unwrap())
}

fn found(n: u64) -> ReferenceRead {
    ReferenceRead::Found { reference: Box::new(issue(n)) }
}

pub(super) fn open(path: &Path) -> GithubCache {
    GithubCache::open(Arc::new(CacheFile::open(path, &[&super::PART])), crate::clock::Clock::system())
}

fn version_of(path: &Path) -> i64 {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_query_value(None, "user_version", OneValue::read).unwrap()
}

#[test]
fn a_failure_only_delays_reads_by_the_account_that_asked() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    let (ada, grace) = ("ada".into(), "grace".into());
    let fresh = Duration::from_secs(60);
    let read = |id| cache.claim(&[item(7)], id, fresh);
    let (first, _) = read(&ada);
    let (same, joining) = read(&ada);
    assert!(same.is_none());
    assert_eq!(joining.len(), 1);
    let (second, waiting) = read(&grace);
    assert!(second.is_some() && waiting.is_empty());
    let now = now_ms();
    cache.keep_for(Some(&ada), vec![(item(7), Err("access denied".into()))], now);
    drop(first);
    assert!(read(&ada).0.is_none());
    cache.keep_for(Some(&grace), vec![(item(7), Ok(Some(issue(7))))], now - 1);
    drop(second);
    assert_eq!(cache.summary_for(&item(7), &grace), Some(found(7)));
    assert!(matches!(cache.summary_for(&item(7), &ada), Some(ReferenceRead::Unread { .. })));
    let mut changes = cache.changes();
    cache.keep_for(Some(&ada), vec![(item(7), Ok(None))], now + 1);
    assert_eq!(cache.summary_for(&item(7), &ada), Some(ReferenceRead::Missing));
    assert!(!cache.summary_kept(&item(7)).unwrap().failed_since);
    assert!(matches!(changes.try_recv(), Err(tokio::sync::broadcast::error::TryRecvError::Empty)));
}

/// A read that failed isn't kept, since why it failed says nothing of what's on GitHub.
#[test]
fn what_was_read_is_kept_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    cache.keep(
        vec![(item(1), Ok(Some(issue(1)))), (item(2), Ok(None)), (item(3), Err("GitHub is down".into()))],
        now_ms(),
    );
    cache.keep_rules(vec![(project(), BranchName::from("main"), Rules::default())], now_ms());
    let seven = pull_request(7, now_ms());
    keep_pull(&cache, &seven);
    drop(cache);

    let again = open(&path);

    assert_eq!(again.summary(&item(1)), Some(found(1)));
    assert_eq!(again.summary(&item(2)), Some(ReferenceRead::Missing));
    assert_eq!(again.summary(&item(3)), None);
    let rules = again.rules_of(&GithubRepositoryName::named("EXAMPLE/project"), Duration::from_secs(60));
    assert_eq!(rules, [(BranchName::from("main"), Rules::default())]);
    let fresh = Duration::from_secs(60);
    assert_eq!(again.fresh_pull_request(&item(7), fresh, fresh), Some(given(&seven)));
}

#[test]
fn a_file_of_another_form_is_started_again_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    open(&path).keep(vec![(item(1), Ok(Some(issue(1))))], now_ms());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", VERSION + 1).unwrap();
    drop(conn);

    let of_another_form = open(&path);

    assert_eq!(of_another_form.summary(&item(1)), None);
    assert_eq!(version_of(&path), VERSION);
    of_another_form.keep(vec![(item(2), Ok(Some(issue(2))))], now_ms());
    drop(of_another_form);
    assert_eq!(open(&path).summary(&item(2)), Some(found(2)), "kept in the file of this form");
}

#[test]
fn what_nothing_asks_about_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let cache = open(&path);
    cache.keep(vec![(item(1), Ok(Some(issue(1)))), (item(2), Ok(Some(issue(2))))], now_ms());
    cache.age(KEPT_FOR.checked_sub(Duration::from_secs(60)).unwrap());
    assert!(cache.summary(&item(1)).is_some(), "asked about, so kept");

    cache.age(Duration::from_secs(120));
    cache.keep(vec![(item(3), Ok(Some(issue(3))))], now_ms());

    assert!(cache.summary(&item(1)).is_some());
    assert_eq!(cache.summary(&item(2)), None);
    drop(cache);
    let again = open(&path);
    assert_eq!(again.summary(&item(2)), None, "forgotten in the file too");
    assert_eq!(again.summary(&item(3)), Some(found(3)));
}

/// It holds for a summary, a branch's rules and a pull request's facets alike, so what's shown never goes back.
#[test]
fn a_read_that_lands_late_leaves_what_a_newer_one_kept() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    let began = now_ms();
    let (older, newer) = (began - 1_000, began);
    let mut merged = pull_request(7, newer);
    merged.summary.said.state = PrState::Merged;
    let ruled: Rules =
        serde_json::from_value(serde_json::json!({ "required": [["test", null]], "visible_contexts": [] })).unwrap();

    let Reference::Issue(mut renamed) = issue(1) else { unreachable!() };
    renamed.summary.said.about.title = "Renamed".into();
    let renamed = Reference::Issue(renamed);
    cache.keep(vec![(item(1), Ok(Some(renamed)))], newer);
    cache.keep_rules(vec![(project(), BranchName::from("main"), ruled.clone())], newer);
    keep_pull(&cache, &merged);
    cache.keep(vec![(item(1), Ok(Some(issue(1))))], older);
    cache.keep_rules(vec![(project(), BranchName::from("main"), Rules::default())], older);
    keep_pull(&cache, &pull_request(7, older));

    let Some(ReferenceRead::Found { reference }) = cache.summary(&item(1)) else { panic!("no summary kept") };
    assert_eq!(reference.about().map(|about| about.title.as_str()), Some("Renamed"));
    assert_eq!(cache.rules_of(&project(), Duration::MAX), vec![(BranchName::from("main"), ruled)]);
    assert_eq!(cache.fresh_pull_request(&item(7), Duration::MAX, Duration::MAX), Some(given(&merged)));
}

/// A summary kept on its own, as a chip's read can be, leaves out checks of another head, so the commit before a push
/// isn't taken for its head: the pull request is known without them, and isn't fresh.
#[test]
fn checks_of_another_head_than_the_summarys_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    cache.keep_rules(vec![(project(), BranchName::from("main"), Rules::default())], now_ms());
    let read = pull_request(7, now_ms());
    keep_pull(&cache, &read);
    let fresh = Duration::from_secs(60);
    assert_eq!(cache.fresh_pull_request(&item(7), fresh, fresh), Some(given(&read)), "of the head they ran on");

    let link = PullRequestLink {
        review: None,
        repository: project(),
        number: IssueNumber::try_from(7).unwrap(),
        url: read.said().about.url.clone(),
    };
    assert_eq!(cache.linked_state(&link), Some(read.said().state));
    assert!(cache.has_details(&link));
    let fork = PullRequestLink { url: "https://github.com/fork/project/pull/7".into(), ..link.clone() };
    assert_eq!(cache.linked_state(&fork), None);
    assert!(!cache.has_details(&fork));

    let mut pushed = read.clone();
    pushed.summary.said.head = "pushed".into();
    cache.keep(vec![(item(7), Ok(Some(summary_of(&pushed))))], now_ms());

    let known = cache.pull_request(&item(7)).unwrap();
    assert_eq!(known.said().head, "pushed".into());
    assert_eq!(known.checks, None, "not the head's");
    assert!(!cache.has_details(&link));
    assert!(known.history.is_some() && known.stack.is_some(), "the rest still known");
    assert_eq!(cache.fresh_pull_request(&item(7), fresh, fresh), None);
}

/// A merged one's need none.
#[test]
fn an_open_pull_request_is_fresh_only_with_its_branchs_rules() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    let open = pull_request(7, now_ms());
    keep_pull(&cache, &open);
    let fresh = Duration::from_secs(60);
    assert_eq!(cache.fresh_pull_request(&item(7), fresh, fresh), None, "no rules");
    assert!(cache.pull_request(&item(7)).unwrap().checks_said().is_some_and(|checks| !checks.requirements_known));

    cache.keep_rules(vec![(project(), BranchName::from("main"), Rules::default())], now_ms());

    assert_eq!(cache.fresh_pull_request(&item(7), fresh, fresh), Some(given(&open)));
}

#[test]
fn reading_a_pull_request_only_renews_the_rules_for_its_destination() {
    let dir = tempfile::tempdir().unwrap();
    let cache = open(&dir.path().join("github-cache.db"));
    let now = now_ms();
    keep_pull(&cache, &pull_request(7, now));
    let rules = ["main", "other"].map(|branch| (project(), BranchName::from(branch), Rules::default()));
    cache.keep_rules(rules.into(), now);
    cache.age(KEPT_FOR.checked_sub(Duration::from_hours(1)).unwrap());

    cache.pull_request(&item(7)).unwrap();
    cache.age(Duration::from_hours(2));
    cache.keep(Vec::new(), now);

    assert_eq!(cache.rules_of(&project(), Duration::MAX), [(BranchName::from("main"), Rules::default())]);
}
