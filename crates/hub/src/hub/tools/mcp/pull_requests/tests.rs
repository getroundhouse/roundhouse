use super::*;

#[test]
fn reads_reject_arguments_their_schema_does_not_allow() {
    assert!(read_arguments(json!({"arguments":{"pull_requests":[7],"until":"merged"}}).as_object().unwrap()).is_err());
}

#[test]
fn a_queue_check_names_its_test_merge_and_does_not_guess_which_checks_are_required() {
    let mut pr = protocol::fixtures::pull_request(7);
    pr.summary.said.queue = Some(protocol::model::QueueState::AwaitingChecks);
    let checks = pr.checks.as_mut().unwrap();
    checks.read_at_ms = 2500;
    checks.said.revision = Some("test-merge".into());
    checks.said.requirements_known = false;
    let item = record(&pr);

    assert_eq!(item["state"], "open");
    assert_eq!(item["queued"], true);
    assert_eq!(item["queue"], "awaiting_checks");
    assert_eq!(item["head"], "head-7");
    assert_eq!(item["checks"]["revision"], "test-merge");
    assert_eq!(item["checks"]["observed_at"], "1970-01-01T00:00:02.500Z");
    assert_eq!(item["checks"]["requirements_known"], false);
    assert!(item["checks"]["items"][0].get("required").is_none());
    assert_eq!(item["stack"]["destination"], "main");
}

#[test]
fn a_pr_read_names_the_failure_reason_only_for_failed_checks() {
    use protocol::model::CheckFailure;

    let mut pr = protocol::fixtures::checked(protocol::fixtures::pull_request(7), 1, 2, 1);
    pr.checks.as_mut().unwrap().said.checks[1].failure = Some(CheckFailure::Cancelled);
    let item = record(&pr);
    let checks = &item["checks"]["items"];
    assert!(checks[0].get("failure").is_none());
    assert_eq!(checks[1]["state"], "failed");
    assert_eq!(checks[1]["failure"], "cancelled");
    assert_eq!(checks[2]["failure"], "unknown");
    assert!(checks[3].get("failure").is_none());
}
