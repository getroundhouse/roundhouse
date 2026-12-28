use std::path::Path;
use std::sync::Arc;

use github::{GithubProfile, TokenOwner};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccountId, GithubToken, GithubUser, GithubUserId, UnusableLogin};
use protocol::worker::{GitCredential, GitCredentialSet, GitIdentity, GithubCredential};
use telemetry_sdk::testing::Logs;
use test_worker::WorkerAnswer;
use tokio::sync::watch;

use super::super::{Credential, Following};
use super::support::Linked;
use crate::github_logins::{Connect, DefaultCredential, GithubLogins, ProjectCredentials};
use crate::store::tests::store_with_session;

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

/// The changes come as fast as the hub can make them, so a worker applying one when the next comes is sent only the
/// newest after.
#[tokio::test]
async fn a_worker_is_sent_each_change_in_the_order_made_ending_with_the_newest() {
    let linked = Linked::new().await;
    let before = linked.asked::<GitCredentialSet>().len();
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
    linked.follow(Credential::Project("r".into(), credential.subscribe()));

    for set in &made {
        credential.send_replace(ProjectCredentials::new(set.clone()));
        tokio::task::yield_now().await;
    }

    let made: Vec<_> = made.iter().map(DefaultCredential::for_workers).collect();
    let sent = || linked.asked::<GitCredentialSet>().split_off(before);
    let newest = || sent().last().is_some_and(|set| Some(&set.credential) == made.last());
    waiting::task::until(waiting::LIMIT, "the newest credential to be sent", newest).await;
    let mut in_order = made.iter();
    assert!(sent().iter().all(|set| in_order.any(|made| *made == set.credential)), "{:?}", sent());
}

#[tokio::test]
async fn a_local_worker_that_cannot_apply_the_project_login_cannot_go_on_with_the_machines_login() {
    let linked = Linked::new().await;
    let refused = || Err(ApiError::new(ErrorCode::Unavailable, "git is older than 2.31"));
    let taken = |worker: GithubCredential, local| {
        let worker = watch::Sender::new(worker).subscribe();
        Following(Credential::Workspace { worker, local }).taken(&linked.link, refused())
    };

    assert_eq!(taken(account("first"), true).unwrap_err().code, ErrorCode::Unavailable);
    assert!(taken(account("first"), false).is_ok(), "one elsewhere has no login of a person's to fall back to");
    assert!(taken(GithubCredential::MachineLogin, true).is_ok());
}

/// Nothing logs a token, nor who an account is.
#[tokio::test]
async fn a_worker_that_doesnt_apply_a_set_is_said_and_used_on_and_no_token_is_logged() {
    let linked = Linked::new().await;
    let old_git = |_: &GitCredentialSet| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Unavailable, "its git is older than 2.31"))))
    };
    linked.worker.on(old_git);
    let logs = Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let logins = logins_in(dir.path());
    let following = linked.follow(Credential::Project("r".into(), logins.project_credentials()));

    let id = connect(&logins, "github_pat_a_secret", None);
    until_unapplied(&logs, 1).await;
    connect(&logins, "github_pat_another_secret", Some(&id));
    until_unapplied(&logs, 2).await;

    let logged = logs.text();
    assert!(!following.is_finished() && linked.link.is_open());
    assert!(logged.contains("its git is older than 2.31"), "{logged}");
    // Ada's username, which is her name too, and her email. "ada" alone is in other words, such as "unreadable".
    for who in ["\"ada", "7+ada"] {
        assert!(!logged.contains(who), "an account is logged only by its ID: {logged}");
    }
    assert!(!logged.contains("secret"), "{logged}");
}

async fn until_unapplied(logs: &Logs, count: usize) {
    let said = || logs.text().matches("worker.credential_unapplied").count() == count;
    waiting::task::until(waiting::LIMIT, "the worker's refusal to be logged", said).await;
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
