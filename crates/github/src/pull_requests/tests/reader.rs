//! Following #7 needs #3 below it and only the stack entry of #8 above it.

use protocol::model::{ChecksRollup, GithubRepositoryName, GithubToken, PullRequestSelection};

use super::*;
use crate::{Answer, Github, GithubConfig, PullRequestsAsk, Script, StandIn};

pub(super) fn answer_with(repositories: Value, remaining: u32, errors: &[Value]) -> Answer {
    let mut data = repositories;
    data["rateLimit"] = json!({"cost":1,"limit":5000,"remaining":remaining,"resetAt":"2026-01-01T01:00:00Z"});
    let mut body = json!({ "data": data });
    if !errors.is_empty() {
        body["errors"] = json!(errors);
    }
    Answer::With { status: 200, headers: Vec::new(), body: body.to_string() }
}

pub(super) fn repository(at: usize, name: &str, parts: &[(&str, Value)]) -> (String, Value) {
    let mut repository =
        json!({"nameWithOwner": format!("example/{name}"), "url": format!("https://github.com/example/{name}")});
    for (alias, part) in parts {
        repository[*alias] = part.clone();
    }
    (format!("r{at}"), repository)
}

pub(super) fn answer(repositories: Vec<(String, Value)>) -> Answer {
    answer_with(Value::Object(repositories.into_iter().collect()), 4900, &[])
}

fn connection(nodes: &[Value], after: Option<&str>, count: u64) -> Value {
    json!({"nodes":nodes,"totalCount":count,"pageInfo":{"hasNextPage":after.is_some(),"endCursor":after}})
}

fn entries() -> Vec<Value> {
    [(8, 3, "head-7", None), (3, 1, "main-head", Some("SUCCESS")), (7, 2, "head-3", Some("PENDING"))]
        .into_iter()
        .map(|(number, position, base, state)| {
            json!({"position":position,"pullRequest":{"number":number,"state":"OPEN",
                "title":format!("Change {number}"), "url":format!("https://example.test/pull/{number}"),
                "headRefOid": format!("head-{number}"), "baseRefOid": base,
                "statusCheckRollup": state.map(|state| json!({"state":state}))}})
        })
        .collect()
}

fn reported(name: &str, head: &str, pending: bool) -> Value {
    json!({"__typename":"CheckRun","name":name,"url":"https://example.test/check","startedAt":"2026-01-01T00:00:00Z",
        "isRequired":name=="checks","status":if pending {"IN_PROGRESS"} else {"COMPLETED"},"conclusion":"SUCCESS",
        "checkSuite":{"createdAt":"2026-01-01T00:00:00Z","commit":{"oid":head},"app":{"databaseId":1},"workflowRun":{"runNumber":1,"workflow":{"id":"workflow"}}}})
}

/// A pull request with every field any part asks for.
pub(super) fn pull_request(number: u64) -> Value {
    let head = format!("head-{number}");
    let base = if number == 7 { "head-3" } else { "main-head" };
    json!({"number":number,"url":format!("https://example.test/pull/{number}"),"title":"Synthetic change","state":"OPEN","isDraft":false,
        "headRefOid":head,"baseRefOid":base,"baseRefName":if number==7 {"lower"} else {"main"},"headRefName":"branch",
        "mergeStateStatus":"CLEAN","mergeable":"MERGEABLE","reviewDecision":null,"potentialMergeCommit":null,"mergeQueueEntry":null,
        "reviews":{"nodes":[]},"timelineItems":{"nodes":[]},"stackEntry":{"position":if number==7 {2} else {1}},
        "createdAt":"2026-01-01T00:00:00Z","author":{"login":"ada"},"comments":{"totalCount":2},"bodyText":"Why",
        "labels":{"nodes":[]},"additions":3,"deletions":1,"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING"}}}]},
        "stack":{"id":"S1","baseRefName":"main","entries":connection(&entries(),None,3)},
        "baseRef":{"compare":{"behindBy":0,"baseTarget":{"oid":base},"headTarget":{"oid":head}}},
        "statusCheckRollup":{"commit":{"oid":head},"contexts":connection(&[reported("checks",&head,number==7)],None,1)}})
}

pub(super) fn rules() -> Value {
    json!({"branchProtectionRule":null,"refUpdateRule":null,"rules":connection(&[json!({"type":"REQUIRED_STATUS_CHECKS",
        "repositoryRuleset":{"enforcement":"ACTIVE"},"parameters":{"requiredStatusChecks":[{"context":"checks","integrationId":1}]}})],None,1)})
}

fn looked_at() -> Value {
    let mut first = pull_request(7);
    first["statusCheckRollup"]["contexts"] = connection(&[reported("checks", "head-7", true)], Some("checks-2"), 2);
    first
}

/// Read #7, then two pages of its stack and the rest of its checks, then #3. Confirm both and the stack with
/// the rules of `main`.
fn rounds(confirmed: Value) -> Vec<Answer> {
    let first = json!({"stack":{"id":"S1","entries":connection(&entries()[..1], Some("stack-2"), 3)}});
    let rest = json!({"stack":{"id":"S1","entries":connection(&entries()[1..], None, 3)}});
    let mut checks = json!({"headRefOid":"head-7","potentialMergeCommit":null});
    checks["statusCheckRollup"] =
        json!({"commit":{"oid":"head-7"},"contexts":connection(&[reported("extra", "head-7", false)], None, 2)});
    vec![
        answer(vec![repository(0, "project", &[("p7", looked_at())])]),
        answer(vec![repository(0, "project", &[("s7", first), ("c7", checks)])]),
        answer(vec![repository(0, "project", &[("s7", rest)])]),
        answer(vec![repository(0, "project", &[("p3", pull_request(3))])]),
        answer(vec![repository(
            0,
            "project",
            &[("b0", rules()), ("s3", confirmed.clone()), ("v3", pull_request(3)), ("v7", confirmed)],
        )]),
    ]
}

fn unmoved() -> Value {
    pull_request(7)
}

fn moved() -> Value {
    let mut moved = looked_at();
    moved["headRefOid"] = json!("new-head");
    moved
}

pub(super) fn ask(name: &'static str, numbers: &[u64]) -> PullRequestsAsk {
    let repository = GithubRepositoryName::new("example", name).unwrap();
    let numbers = numbers.iter().map(|n| PullRequestNumber::try_from(*n).unwrap()).collect::<Vec<_>>();
    PullRequestsAsk::selected(repository, PullRequestSelection::try_from(numbers).unwrap()).with_open_dependencies()
}

pub(super) async fn read(
    answers: Vec<Answer>,
    asks: Vec<PullRequestsAsk>,
) -> (super::super::asked::PullRequestsRead, Vec<String>) {
    let github = StandIn::with(Script { graphql: answers, ..Script::default() }).await;
    let calls = Github::new(GithubConfig::at(github.api()));

    let read = calls.read_pull_requests(&GithubToken::new("a-token"), asks, crate::Leaving::ForOthers).await;

    let queries = github.asked().into_iter().filter(|asked| asked.starts_with("post /graphql ")).collect();
    (read, queries)
}

pub(super) fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}

#[test]
fn a_queue_removal_keeps_its_date_even_without_a_reason_and_a_merge_isnt_a_problem() {
    let removal = |reason: Option<&str>| {
        let mut pr = pull_request(7);
        pr["timelineItems"]["nodes"] = json!([{"createdAt":"2026-01-01T00:00:00Z","reason":reason}]);
        super::super::facets::history(&pr).unwrap().left_queue
    };

    let manual = removal(Some("manual")).unwrap();
    let unnamed = removal(None).unwrap();

    assert_eq!(manual.reason, "manual");
    assert_eq!(unnamed.at_ms, manual.at_ms);
    assert!(unnamed.reason.is_empty());
    assert_eq!(removal(Some("merged")), None);
}

#[tokio::test]
async fn a_read_takes_in_what_is_under_it_reads_every_page_and_confirms_nothing_moved() {
    let (read, queries) = read(rounds(unmoved()), vec![ask("project", &[7])]).await;

    let pulls = read.answers.into_iter().next().unwrap().unwrap();
    let snapshot = &pulls.snapshot;
    assert!(snapshot.pull_requests.iter().all(|pr| pr.stack_said().unwrap().members.is_none()));
    assert_eq!(snapshot.repository.name_with_owner, "example/project");
    assert_eq!(snapshot.pull_requests.iter().map(|row| row.number).collect::<Vec<_>>(), [number(3), number(7)]);
    let upper = pulls.with_stack(number(7)).unwrap();
    let (stack, checks) = (upper.stack_said().unwrap(), upper.checks_said().unwrap());
    assert_eq!(stack.dependencies, [number(3)]);
    let members = stack.members.as_ref().unwrap();
    let positions: Vec<_> = members.iter().map(|member| (member.number.get(), member.rollup)).collect();
    assert_eq!(positions, [(3, Some(ChecksRollup::Running)), (7, Some(ChecksRollup::Running)), (8, None)]);
    assert_eq!(members[0].title, snapshot.get(number(3)).unwrap().said().about.title);
    let above = &members[2];
    assert_eq!(above.title, "Change 8");
    assert_eq!(above.url, "https://example.test/pull/8");
    assert_eq!((above.head.as_str(), above.base.as_str()), ("head-8", "head-7"));
    assert_eq!(checks.checks.len(), 2);
    assert_eq!(stack.linear, Some(true));
    assert!(checks.checks.iter().any(|check| check.required && check.state == CheckState::Pending));
    let asked = ["p7: pullRequest", "s7: pullRequest", "s7: pullRequest", "p3: pullRequest", "v7: pullRequest"];
    for (query, asked) in queries.iter().zip(asked) {
        assert!(query.contains(asked), "{asked} in {query}");
    }
    assert!(queries[1].contains("c7: pullRequest") && queries[4].contains("b0: ref("), "{queries:?}");
    assert!(queries[4].contains("compare(headRef:") && queries.len() == 5, "{queries:?}");
    for page in [&queries[1], &queries[2], &queries[4]] {
        assert!(page.contains("pullRequest { number state headRefOid baseRefOid"), "{page}");
    }
    let member_fields = "title url statusCheckRollup { state }";
    assert!(queries[1..3].iter().all(|query| query.contains(member_fields)));
    assert!(!queries[3].contains("entries("));
    assert!(!queries[4].contains(member_fields));
    assert_eq!(queries[4].matches("entries(").count(), 1);
}

#[tokio::test]
async fn the_summary_kept_is_the_one_confirmed() {
    let mut retitled = unmoved();
    retitled["title"] = json!("Retitled");
    retitled["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!("SUCCESS");

    let (read, _) = read(rounds(retitled), vec![ask("project", &[7])]).await;

    let summary = read.summaries.iter().find(|read| read.number == number(7)).unwrap();
    let title = summary.summary.as_ref().unwrap().about().map(|about| about.title.clone());
    assert_eq!(title.as_deref(), Some("Retitled"));
    let facets = read.facets.iter().find(|read| read.number == number(7)).unwrap();
    assert_eq!(facets.facets.summary.about.title, "Retitled");
    let pulls = read.answers[0].as_ref().unwrap();
    let direct = pulls.with_stack(number(7)).unwrap();
    let members = direct.stack_said().unwrap().members.as_ref().unwrap();
    assert_eq!(members[1].title, direct.said().about.title);
    assert_eq!(members[1].rollup, Some(ChecksRollup::Passed));
    assert_eq!(members, &facets.facets.membership.as_ref().unwrap().members);
}

#[tokio::test]
async fn rules_an_ask_knows_arent_read_again() {
    let (first, _) = read(rounds(unmoved()), vec![ask("project", &[7])]).await;
    let branches: Vec<_> = first.rules.iter().map(|read| read.branch.as_str()).collect();
    assert_eq!(branches, ["main"]);
    let known_rules = first.rules.into_iter().map(|read| (read.branch, read.rules)).collect();

    let mut next = ask("project", &[7]);
    next.known_rules = known_rules;
    let (again, queries) = read(rounds(unmoved()), vec![next]).await;

    assert!(again.rules.is_empty(), "{:?}", again.rules);
    assert!(queries.iter().all(|query| !query.contains("b0: ref(")), "{queries:?}");
    let snapshot = again.answers.into_iter().next().unwrap().unwrap().snapshot;
    let upper = snapshot.get(number(7)).unwrap();
    let checks = &upper.checks_said().unwrap().checks;
    assert!(checks.iter().any(|check| check.required && check.state == CheckState::Pending), "{upper:?}");
}

#[tokio::test]
async fn a_read_whose_pull_requests_moved_under_it_reads_again_and_fails_once_they_keep_moving() {
    let mut restacked = unmoved();
    restacked["stack"]["entries"]["nodes"][0]["pullRequest"]["state"] = json!("CLOSED");
    let once = [rounds(restacked), rounds(unmoved())].concat();
    let always = [rounds(moved()), rounds(moved()), rounds(moved())].concat();

    let (read_once, asked_once) = read(once, vec![ask("project", &[7])]).await;
    let (read_always, asked_always) = read(always, vec![ask("project", &[7])]).await;

    let snapshot = read_once.answers.into_iter().next().unwrap().unwrap().snapshot;
    assert_eq!(snapshot.get(number(7)).unwrap().said().head.as_str(), "head-7");
    assert_eq!(asked_once.len(), 10);
    let unread = read_always.answers.into_iter().next().unwrap().unwrap_err();
    assert_eq!((unread.error.code, unread.affected), (ErrorCode::Conflict, vec![number(7)]));
    assert_eq!(asked_always.len(), 15);
}

#[tokio::test]
async fn a_pull_request_under_it_that_github_doesnt_have_fails_the_read_about_it_and_those_above_it() {
    let mut answers = rounds(unmoved());
    let not_found = json!({"type":"NOT_FOUND","path":["r0","p3"],"message":"Could not resolve to a PullRequest."});
    answers[3] = answer_with(json!({"r0":{"nameWithOwner":"example/project","url":"u","p3":null}}), 4900, &[not_found]);

    let (read, queries) = read(answers, vec![ask("project", &[7])]).await;

    let unread = read.answers.into_iter().next().unwrap().unwrap_err();
    assert_eq!((unread.error.code, unread.about), (ErrorCode::NotFound, Some(number(3))));
    assert_eq!(unread.affected, [number(3), number(7)]);
    assert_eq!(queries.len(), 4, "nothing more once it failed");
}
