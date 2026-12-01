//! What's made of GitHub's answers, part by part: checks, which of them are required, stacks and pages.

use super::*;

fn run(created: &str, conclusion: &str) -> Value {
    json!({"__typename":"CheckRun", "name":"checks", "url":"https://example.test/check", "status":"COMPLETED",
        "conclusion":conclusion, "createdAt":created, "startedAt":created, "isRequired":true,
        "checkSuite":{"createdAt":"0","commit":{"oid":"head"},"app":{"databaseId":1},"workflowRun":{"runNumber":1,"workflow":{"id":"w"}}}})
}
fn pr() -> Value {
    json!({"headRefOid":"head", "potentialMergeCommit":{"oid":"merge"}})
}
fn checks(nodes: &[Value], revision: &str) -> Value {
    json!({"commit":{"oid":revision},"contexts":{"nodes":nodes}})
}

#[test]
fn an_old_revision_cannot_satisfy_the_new_heads_checks() {
    let mut out = Vec::new();
    let stale = parse::checks(&checks(&[run("1", "SUCCESS")], "old-head"), &pr(), &mut out);
    assert_eq!(stale.unwrap_err().code, ErrorCode::Conflict);
    let mismatched = parse::checks(&checks(&[run("1", "SUCCESS")], "merge"), &pr(), &mut out);
    assert_eq!(mismatched.unwrap_err().code, ErrorCode::Conflict);
}

#[test]
fn a_queued_rerun_replaces_a_previous_success_without_needing_a_start_time() {
    let mut pending = run("2", "SUCCESS");
    pending["status"] = json!("QUEUED");
    pending["conclusion"] = Value::Null;
    pending["startedAt"] = Value::Null;
    let mut out = Vec::new();
    parse::checks(&checks(&[pending, run("1", "SUCCESS")], "head"), &pr(), &mut out).unwrap();

    let observed = Policy::default().checks(out);

    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].state, CheckState::Pending);
}

/// `name` in the `number`th run of the workflow, `conclusion` or still running, started at `started`.
fn job(name: &str, number: u64, conclusion: Option<&str>, started: &str) -> Value {
    let mut job = run(started, conclusion.unwrap_or("SUCCESS"));
    job["name"] = json!(name);
    job["checkSuite"]["workflowRun"]["runNumber"] = json!(number);
    if conclusion.is_none() {
        (job["status"], job["conclusion"]) = (json!("IN_PROGRESS"), Value::Null);
    }
    job
}

/// Pushing a commit again starts its workflow again, as pushing a stack's branches together does, and GitHub cancels
/// the run already going, whose `checks` fails before the newer's has started.
#[test]
fn a_cancelled_runs_checks_dont_count_while_another_run_of_its_workflow_goes_on() {
    let nodes =
        [job("build", 1, Some("CANCELLED"), "1"), job("checks", 1, Some("FAILURE"), "2"), job("build", 2, None, "1")];
    let mut reported = Vec::new();
    parse::checks(&checks(&nodes, "head"), &pr(), &mut reported).unwrap();
    let mut policy = Policy::default();
    policy
        .include(&json!({"branchProtectionRule":null,"refUpdateRule":{"requiredStatusCheckContexts":["checks"]},
        "rules":{"nodes":[]}}))
        .unwrap();

    let observed = policy.checks(reported);

    let states: Vec<_> = observed.iter().map(|check| (check.name.as_str(), check.state)).collect();
    assert_eq!(states, [("build", CheckState::Pending), ("checks", CheckState::Pending)]);
}

/// Both runs are made in the same second, so GitHub can cancel the newer and keep the older.
#[test]
fn the_run_kept_counts_whichever_was_made_first() {
    let nodes = [
        job("build", 1, Some("SUCCESS"), "1"),
        job("checks", 1, Some("SUCCESS"), "3"),
        job("build", 2, Some("CANCELLED"), "2"),
        job("checks", 2, Some("FAILURE"), "4"),
    ];
    let mut reported = Vec::new();
    parse::checks(&checks(&nodes, "head"), &pr(), &mut reported).unwrap();

    let observed = Policy::default().checks(reported);

    let states: Vec<_> = observed.iter().map(|check| (check.name.as_str(), check.state)).collect();
    assert_eq!(states, [("build", CheckState::Passed), ("checks", CheckState::Passed)]);
}

/// A run cancelled with none beside it still counts, as cancelled.
#[test]
fn a_cancelled_run_with_none_beside_it_counts() {
    let nodes = [job("build", 1, Some("CANCELLED"), "1"), job("checks", 1, Some("FAILURE"), "2")];
    let mut reported = Vec::new();
    parse::checks(&checks(&nodes, "head"), &pr(), &mut reported).unwrap();

    let observed = Policy::default().checks(reported);

    assert!(observed.iter().all(|check| check.state == CheckState::Failed));
}

/// A rerun is the same run, so the jobs it didn't run again still count, and one cancelled and run again isn't
/// cancelled any more.
#[test]
fn a_rerun_keeps_the_jobs_it_didnt_run_again() {
    let mut rerun = job("checks", 2, Some("SUCCESS"), "5");
    rerun["checkSuite"]["createdAt"] = json!("1");
    let nodes = [
        job("build", 2, Some("SUCCESS"), "1"),
        job("checks", 2, Some("CANCELLED"), "2"),
        job("build", 1, Some("CANCELLED"), "1"),
        rerun,
    ];
    let mut reported = Vec::new();
    parse::checks(&checks(&nodes, "head"), &pr(), &mut reported).unwrap();

    let observed = Policy::default().checks(reported);

    let states: Vec<_> = observed.iter().map(|check| (check.name.as_str(), check.state)).collect();
    assert_eq!(states, [("build", CheckState::Passed), ("checks", CheckState::Passed)]);
}

/// Statuses and checks from an app's own suites aren't in a workflow's runs, and runs none of which was cancelled
/// each count, so none of them is left out but by name.
#[test]
fn checks_outside_a_workflow_and_runs_not_cancelled_all_count() {
    let status = |context: &str, created: &str| {
        json!({"__typename":"StatusContext","context":context,"targetUrl":null,"state":"SUCCESS",
            "createdAt":created,"isRequired":false,"commit":{"oid":"head"}})
    };
    let mut app = run("1", "SUCCESS");
    (app["name"], app["checkSuite"]["workflowRun"]) = (json!("app"), Value::Null);
    let mut later = run("1", "SUCCESS");
    later["checkSuite"]["workflowRun"]["runNumber"] = json!(2);
    let nodes = [status("first", "1"), status("second", "2"), app, later];
    let mut reported = Vec::new();
    parse::checks(&checks(&nodes, "head"), &pr(), &mut reported).unwrap();

    let observed = Policy::default().checks(reported);

    let mut names: Vec<_> = observed.iter().map(|check| check.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["app", "checks", "first", "second"]);
}

#[test]
fn effective_requirements_union_rules_and_protections_and_missing_checks_wait() {
    let mut policy = Policy::default();
    policy
        .include(&json!({"refUpdateRule":null,"branchProtectionRule":{"requiresStatusChecks":true,
        "requiredStatusChecks":[{"context":"classic", "app":null}]},
        "rules":{"nodes":[{"type":"REQUIRED_STATUS_CHECKS", "repositoryRuleset":{"enforcement":"ACTIVE"},
        "parameters":{"requiredStatusChecks":[{"context":"checks","integrationId":1}]}}]}}))
        .unwrap();
    let mut reported = Vec::new();
    parse::checks(&checks(&[run("1", "SUCCESS")], "head"), &pr(), &mut reported).unwrap();

    let observed = policy.checks(reported);

    assert_eq!(observed.len(), 2);
    assert!(
        observed.iter().any(|check| check.name == "classic" && check.required && check.state == CheckState::Pending)
    );
}

#[test]
fn native_stacks_include_only_open_dependencies_below_the_target() {
    let mut metadata = Metadata::read(
        &json!({"number":7,"state":"OPEN","headRefOid":"h", "baseRefOid":"b", "stackEntry":{"position":3},
        "stack":{"baseRefName":"main"}}),
    )
    .unwrap();
    metadata
        .include(vec![
            json!({"position":1,"pullRequest":{"number":2,"state":"MERGED"}}),
            json!({"position":2,"pullRequest":{"number":3,"state":"OPEN"}}),
            json!({"position":3,"pullRequest":{"number":7,"state":"OPEN"}}),
            json!({"position":4,"pullRequest":{"number":8,"state":"OPEN"}}),
        ])
        .unwrap();

    assert_eq!(metadata.dependencies, [PullRequestNumber::try_from(3).unwrap()]);
    assert_eq!(metadata.destination, "main");
    assert!(metadata.include(vec![json!({"position":2,"pullRequest":null})]).is_err());
}

#[test]
fn incomplete_pagination_is_an_error_not_an_empty_connection() {
    assert!(next(&json!({"pageInfo":{}})).is_err());
    assert!(next(&json!({"pageInfo":{"hasNextPage":true,"endCursor":null}})).is_err());
    assert_eq!(next(&json!({"pageInfo":{"hasNextPage":false}})).unwrap(), None);
}

#[test]
fn non_admin_protection_keeps_missing_required_contexts_pending() {
    let mut policy = Policy::default();
    policy
        .include(&json!({"branchProtectionRule":null,
        "refUpdateRule":{"requiredStatusCheckContexts":["checks","build"]},"rules":{"nodes":[]}}))
        .unwrap();
    let mut reported = Vec::new();
    parse::checks(&checks(&[run("1", "SUCCESS")], "head"), &pr(), &mut reported).unwrap();

    let observed = policy.checks(reported);

    assert!(observed.iter().any(|check| check.name == "build" && check.required && check.state == CheckState::Pending));
    assert!(observed.iter().any(|check| check.name == "checks" && check.required && check.state == CheckState::Passed));
}

#[test]
fn fallback_names_do_not_weaken_provider_specific_requirements() {
    let mut policy = Policy::default();
    policy.include(&json!({"branchProtectionRule":{"requiresStatusChecks":true,"requiredStatusChecks":[{"context":"checks","app":{"databaseId":2}}]},
        "refUpdateRule":{"requiredStatusCheckContexts":["checks"]},"rules":{"nodes":[]}})).unwrap();
    let mut wrong_provider = run("1", "SUCCESS");
    wrong_provider["isRequired"] = json!(false);
    let mut reported = Vec::new();
    parse::checks(&checks(&[wrong_provider], "head"), &pr(), &mut reported).unwrap();

    let observed = policy.checks(reported);

    assert!(observed.iter().any(|check| check.source == "app:2" && check.state == CheckState::Pending));
    assert!(!observed.iter().any(|check| check.required && check.state == CheckState::Passed));
}

#[test]
fn visible_rules_do_not_satisfy_a_hidden_stricter_provider_requirement() {
    let mut policy = Policy::default();
    policy
        .include(&json!({"branchProtectionRule":null,
        "refUpdateRule":{"requiredStatusCheckContexts":["checks"]},
        "rules":{"nodes":[{"type":"REQUIRED_STATUS_CHECKS", "repositoryRuleset":{"enforcement":"ACTIVE"},
        "parameters":{"requiredStatusChecks":[{"context":"checks","integrationId":null}]}}]}}))
        .unwrap();
    let mut wrong_provider = run("1", "SUCCESS");
    wrong_provider["isRequired"] = json!(false);
    let mut reported = Vec::new();
    parse::checks(&checks(&[wrong_provider.clone()], "head"), &pr(), &mut reported).unwrap();

    let observed = policy.checks(reported);

    assert!(observed.iter().any(|check| check.required && check.state == CheckState::Pending));
    let mut right_provider = run("1", "SUCCESS");
    right_provider["checkSuite"]["app"]["databaseId"] = json!(2);
    let mut reported = Vec::new();
    parse::checks(&checks(&[wrong_provider, right_provider], "head"), &pr(), &mut reported).unwrap();

    let observed = policy.checks(reported);

    assert_eq!(observed.len(), 2);
    assert!(observed.iter().all(|check| check.required && check.state == CheckState::Passed));
}
