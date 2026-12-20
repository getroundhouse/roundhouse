use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use github::{GithubProfile, TokenOwner};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccountId, GithubToken, GithubUser, GithubUserId, UnusableLogin};
use protocol::worker::{GitCredential, GitCredentialSet, GitIdentity, GithubCredential, WorkerRequest, WorkerResponse};
use telemetry_sdk::testing::Logs;
use tokio::sync::watch;

use super::super::{Credential, Following, SET_WITHIN};
use super::support::{until, until_set};
use crate::github_logins::{Connect, DefaultCredential, GithubLogins, ProjectCredentials};
use crate::store::tests::store_with_session;
use crate::worker_link::WorkerLink;

fn following(
    credential: watch::Receiver<ProjectCredentials>,
    answer: impl Fn() -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
) -> (Arc<WorkerLink>, watch::Receiver<Vec<GithubCredential>>) {
    let (kept, sets) = watch::channel(Vec::new());
    let link = WorkerLink::answering(move |request| {
        let WorkerRequest::GitCredentialSet(GitCredentialSet { credential }) = request else { panic!("{request:?}") };
        kept.send_modify(|sets| sets.push(credential));
        answer()
    });
    tokio::spawn(Following::new(Arc::clone(&link), Credential::Project("r".into(), credential)).follow());
    (link, sets)
}

fn logins_in(dir: &Path) -> GithubLogins {
    crate::github_logins::tests::logins_over(&Arc::new(store_with_session(dir)), dir, 0)
}

fn connect(logins: &GithubLogins, token: &str, renewing: Option<&GithubAccountId>) -> GithubAccountId {
    connect_as(logins, token, renewing, GithubUser { id: GithubUserId::new(7), name: "ada".into() })
}

fn connect_as(
    logins: &GithubLogins,
    token: &str,
    renewing: Option<&GithubAccountId>,
    user: GithubUser,
) -> GithubAccountId {
    let asked = GithubAccountConnect { token: GithubToken::new(token), id: renewing.cloned() };
    let owner = TokenOwner { user, profile: GithubProfile::default(), ends_at_ms: None };
    let account = logins.connect(&Connect::new(asked, 0).unwrap(), &owner).unwrap().account.id;
    crate::github_logins::tests::heard(logins, &account, &owner, 0);
    account
}

fn adas(token: &str) -> GitCredential {
    let identity = GitIdentity { name: "ada".to_string(), email: "7+ada@users.noreply.github.com".to_string() };
    GitCredential { username: "ada".into(), token: GithubToken::new(token), identity: Some(identity) }
}

fn account(token: &str) -> GithubCredential {
    GithubCredential::Account(adas(token))
}

/// The changes come as fast as the hub can make them, so a link applying one when the next comes is sent only the
/// newest after.
#[tokio::test(start_paused = true)]
async fn every_link_is_sent_each_change_in_the_order_made_ending_with_the_newest() {
    let ada = |token| DefaultCredential::Account {
        account: "g".into(),
        credential: adas(token),
        username: "ada".into(),
        installation: None,
    };
    let blocked =
        DefaultCredential::Blocked { reason: "R".into(), account: Some("g".into()), why: UnusableLogin::Ended };
    let made = [ada("first"), blocked, ada("second")];
    let credential =
        watch::Sender::new(ProjectCredentials::new(DefaultCredential::NoAccount { reason: "Connect one".into() }));
    let mut links: Vec<_> =
        (0..3).map(|_| following(credential.subscribe(), || Some(Ok(WorkerResponse::Ok)))).collect();

    for (at, set) in made.iter().enumerate() {
        credential.send_replace(ProjectCredentials::new(set.clone()));
        for _ in 0..at {
            tokio::task::yield_now().await;
        }
    }

    let made: Vec<_> = made.iter().map(DefaultCredential::for_workers).collect();
    for (link, sets) in &mut links {
        let sets = until(sets, |sets| sets.last() == made.last()).await;
        let mut in_order = made.iter();
        assert!(sets.iter().all(|set| in_order.any(|made| made == set)), "{sets:?}");
        assert!(link.is_open());
    }
}

#[tokio::test(start_paused = true)]
async fn a_worker_left_to_its_machine_is_set_the_machines_login_once_and_follows_nothing() {
    let (kept, sets) = watch::channel(Vec::new());
    let link = WorkerLink::answering(move |request| {
        let WorkerRequest::GitCredentialSet(GitCredentialSet { credential }) = request else { panic!("{request:?}") };
        kept.send_modify(|sets| sets.push(credential));
        Some(Ok(WorkerResponse::Ok))
    });

    let mut following = Following::new(Arc::clone(&link), Credential::Machine);
    // As the link's greeting sets it.
    following.queue().await.unwrap().await.unwrap();
    let followed = tokio::time::timeout(SET_WITHIN, following.follow()).await;

    assert!(followed.is_ok(), "it stopped following, with nothing to follow");
    assert_eq!(*sets.borrow(), [GithubCredential::MachineLogin]);
    assert!(link.is_open());
}

#[tokio::test(start_paused = true)]
async fn a_worker_that_never_answers_holds_up_no_other_link_nor_a_change_and_is_ended_at_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let logins = logins_in(dir.path());
    let (answering, mut answered) = following(logins.project_credentials(), || Some(Ok(WorkerResponse::Ok)));
    let (stuck, mut stuck_sets) = following(logins.project_credentials(), || None);
    let started = tokio::time::Instant::now();

    let id = connect(&logins, "a-token", None);
    until_set(&mut stuck_sets, 1).await;
    logins.disconnect(&id, 0).unwrap();
    let both = until_set(&mut answered, 2).await;
    let stuck_meanwhile = (stuck.is_open(), started.elapsed());
    let ended = tokio::time::timeout(SET_WITHIN * 2, stuck.wait_closed()).await;

    assert_eq!(both[0], account("a-token"));
    assert!(matches!(&both[1], GithubCredential::Blocked { .. }), "{both:?}");
    assert_eq!(stuck_meanwhile, (true, Duration::ZERO), "the other link had both while this one waited");
    let at = started.elapsed();
    assert!(ended.is_ok(), "it was never ended");
    assert!(at >= SET_WITHIN && at < SET_WITHIN + Duration::from_secs(1), "it was ended at {at:?}");
    assert!(answering.is_open());
}

#[tokio::test(start_paused = true)]
async fn a_local_worker_that_cannot_apply_the_project_login_cannot_start_with_the_machines_login() {
    let link = WorkerLink::answering(|_| Some(Err(ApiError::new(ErrorCode::Unavailable, "git is older than 2.31"))));
    let (_, worker) = watch::channel(account("first"));
    let mut following = Following::new(link, Credential::Workspace { worker, local: true });
    let answer = following.queue().await.unwrap();
    let error = following.answered(answer, tokio::time::Instant::now() + SET_WITHIN).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Unavailable);
}

/// Nothing logs a token, nor who an account is.
#[tokio::test(start_paused = true)]
async fn a_worker_that_doesnt_apply_a_set_is_said_and_used_on_and_no_token_is_logged() {
    let logs = Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let logins = logins_in(dir.path());
    let old_git = || Some(Err(ApiError::new(ErrorCode::Unavailable, "its git is older than 2.31")));
    let (cant, mut cant_sets) = following(logins.project_credentials(), old_git);

    let id = connect(&logins, "github_pat_a_secret", None);
    until_set(&mut cant_sets, 1).await;
    connect(&logins, "github_pat_another_secret", Some(&id));
    until_set(&mut cant_sets, 2).await;

    let logged = logs.text();
    assert!(cant.is_open());
    assert_eq!(logged.matches("worker.credential_unapplied").count(), 2, "{logged}");
    assert!(logged.contains("its git is older than 2.31"), "{logged}");
    let sent = |event: &serde_json::Value| event["fields"]["sent"].as_str().unwrap_or_default().to_owned();
    let told: Vec<String> =
        logs.events().iter().filter(|event| event["event"] == "github.credential.changed").map(sent).collect();
    assert!(told.last().unwrap().contains(&id.to_string()), "{logged}");
    // Ada's username, which is her name too, and her email. "ada" alone is in other words, such as "unreadable".
    for who in ["\"ada", "7+ada"] {
        assert!(!logged.contains(who), "an account is logged only by its ID: {logged}");
    }
    assert!(!logged.contains("secret"), "{logged}");
}

#[test]
fn a_deferred_change_survives_reconnection_but_renewal_and_revocation_reach_the_running_worker() {
    let dir = tempfile::tempdir().unwrap();
    let logins = logins_in(dir.path());
    let ada = connect(&logins, "first", None);
    let grace = connect_as(&logins, "second", None, GithubUser { id: GithubUserId::new(8), name: "grace".into() });
    let start = || logins.follow_worker("w".into(), true, false, 0).unwrap();
    let worker = start();
    assert_eq!(*worker.borrow(), account("first"));
    logins.choose_default(Some(&grace), &[], 0).unwrap();
    assert_eq!(*worker.borrow(), account("first"));
    drop(worker);
    // The worker can dial before the provider has declared its capabilities to the new hub.
    let worker = logins.follow_worker("w".into(), false, true, 0).unwrap();
    assert_eq!(*worker.borrow(), account("first"));
    connect(&logins, "renewed", Some(&ada));
    assert_eq!(*worker.borrow(), account("renewed"));
    logins.disconnect(&ada, 0).unwrap();
    assert!(matches!(*worker.borrow(), GithubCredential::Blocked { .. }));
    drop(worker);
    let worker = start();
    let next = worker.borrow().clone();
    assert!(matches!(next, GithubCredential::Account(_)));
    assert_ne!(next, account("renewed"));
    let another = connect(&logins, "another", None);
    logins.set_default(Some(&another), 0).unwrap();
    let stale = logins.choose_default(Some(&grace), &["w".into()], 0).unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(*worker.borrow(), next);
    logins.choose_default(Some(&another), &["w".into()], 0).unwrap();
    assert_eq!(*worker.borrow(), account("another"));
}
