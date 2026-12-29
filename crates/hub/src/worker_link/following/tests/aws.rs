use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::aws_role;
use protocol::model::AwsRole;
use protocol::worker::AwsSet;
use telemetry_sdk::testing::Logs;
use test_worker::WorkerAnswer;
use tokio::task::JoinHandle;

use super::super::Following;
use super::support::Linked;
use crate::hub::tests::save_aws_role;

/// As for a workspace of `r` on a provider other than Local.
async fn following() -> (Linked, JoinHandle<ApiError>) {
    let linked = Linked::new().await;
    let role = linked.hub.projects_aws_role(&"sprites".into(), &"r".into()).await.unwrap();
    let following = linked.follow(role);
    (linked, following)
}

/// After the first, which said there was none as the worker started on Local.
async fn until_sent(linked: &Linked, count: usize) -> Vec<Option<AwsRole>> {
    let sent = || linked.asked::<AwsSet>().split_off(1);
    waiting::task::until(waiting::LIMIT, "the worker to be sent a role", || sent().len() == count).await;
    sent().into_iter().map(|set| set.role).collect()
}

#[tokio::test]
async fn a_worker_is_sent_its_own_projects_role_each_time_that_changes() {
    let (linked, _following) = following().await;
    linked.hub.store().add_project(&"r2".into(), &"repo-r2".into(), "r2", "/r2", 0).unwrap();

    save_aws_role(&linked.hub, "r", Some(aws_role("Deploy"))).await.unwrap();
    until_sent(&linked, 1).await;
    save_aws_role(&linked.hub, "r2", Some(aws_role("Other"))).await.unwrap();
    save_aws_role(&linked.hub, "r", None).await.unwrap();

    let sent = until_sent(&linked, 2).await;
    assert_eq!(sent, [Some(aws_role("Deploy")), None]);
}

fn fails(linked: &Linked, code: ErrorCode) {
    linked.worker.on(move |_: &AwsSet| Some(WorkerAnswer::Now(Err(ApiError::new(code, "made-up trouble")))));
}

#[tokio::test]
async fn a_worker_that_cant_write_its_files_is_said_and_used_on() {
    let logs = Logs::capture();
    let (linked, _following) = following().await;
    fails(&linked, ErrorCode::Internal);

    save_aws_role(&linked.hub, "r", Some(aws_role("Deploy"))).await.unwrap();

    let said = || logs.text().contains("worker.aws_unapplied");
    waiting::task::until(waiting::LIMIT, "the refusal to be logged", said).await;
    save_aws_role(&linked.hub, "r", Some(aws_role("Read"))).await.unwrap();
    until_sent(&linked, 2).await;
}

#[tokio::test]
async fn a_worker_too_old_to_know_of_roles_is_used_only_while_there_is_none() {
    let linked = Linked::new().await;
    fails(&linked, ErrorCode::Unsupported);
    let role = linked.hub.projects_aws_role(&"sprites".into(), &"r".into()).await.unwrap();
    let mut following = Following(role);
    let answer = following.send(&linked.link).unwrap().await;
    following.taken(&linked.link, answer).unwrap();

    save_aws_role(&linked.hub, "r", Some(aws_role("Deploy"))).await.unwrap();

    let failed = waiting::task::for_signal("the worker to have failed", following.follow(&linked.link)).await;
    assert_eq!(failed.code, ErrorCode::Unsupported);
}

#[tokio::test]
async fn a_worker_that_may_not_have_heard_the_role_has_failed() {
    for code in [ErrorCode::Unavailable, ErrorCode::Worker] {
        let (linked, following) = following().await;
        fails(&linked, code);

        save_aws_role(&linked.hub, "r", Some(aws_role("Deploy"))).await.unwrap();

        let failed = waiting::task::for_signal("the worker to have failed", following).await.unwrap();
        assert_eq!((failed.code, failed.message.as_str()), (code, "it didn't take its AWS role: made-up trouble"));
    }
}
