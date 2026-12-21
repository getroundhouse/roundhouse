use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use protocol::client::HubNotice;
use protocol::model::{GithubRepositoryName, GithubToken, Observation, Observed, Reach, RepoUrl, RepositoryId};
use protocol::worker::{GitCredential, RepoUrlReply, WorkerRequest, WorkerResponse};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::super::Checks;
use crate::github_logins::DefaultCredential;
use crate::hub::Hub;
use crate::worker_link::WorkerLink;

pub(super) const CLI: GithubRepositoryName = GithubRepositoryName::named("cli/cli");

/// Has a stand-in worker on the hub's machine read that `r` fetches from `url`, and links it.
pub(super) async fn reads(hub: &Arc<Hub>, url: &str) {
    let url_said = url;
    let url = RepoUrl::try_from(url.to_owned()).unwrap();
    let link = WorkerLink::answering(move |request| {
        assert!(matches!(request, WorkerRequest::ReadRepoUrl(_)), "{request:?}");
        Some(Ok(WorkerResponse::RepoUrl(RepoUrlReply { url: Some(url.clone()) })))
    });
    Arc::clone(hub).read_repo_urls("w".into(), link).await;
    let read = RepoUrl::try_from(url_said.to_owned()).unwrap();
    if read.on_github().is_some() {
        crate::hub::linked_on_github(hub, &read);
    }
    // As the hub's links tell it, once they've looked for the link.
    hub.links.read.notify_one();
}

pub(super) fn account(username: &str, token: &str) -> DefaultCredential {
    let credential = GitCredential { username: username.into(), token: GithubToken::new(token), identity: None };
    DefaultCredential::Account { account: "g".into(), credential, username: username.into(), installation: None }
}

/// Run as the hub runs them, but following `credential` rather than its logins.
pub(super) fn checking(
    hub: &Arc<Hub>,
    credential: watch::Receiver<crate::github_logins::ProjectCredentials>,
) -> JoinHandle<()> {
    tokio::spawn(Checks::new(Arc::clone(hub), credential).run())
}

pub(super) fn checking_counted(
    hub: &Arc<Hub>,
    credential: watch::Receiver<crate::github_logins::ProjectCredentials>,
) -> (JoinHandle<()>, Arc<AtomicUsize>) {
    let completed = Arc::new(AtomicUsize::new(0));
    let checks = Checks::new(Arc::clone(hub), credential).with_completed(Arc::clone(&completed));
    (tokio::spawn(checks.run()), completed)
}

#[derive(Debug)]
pub(super) struct Told {
    pub(super) repo: RepositoryId,
    pub(super) observed: Observed<Reach>,
}

impl Told {
    pub(super) fn reach(&self) -> Reach {
        let (Observed::Current { value } | Observed::AsOf { value, .. }) = &self.observed else {
            panic!("told of no reach: {self:?}")
        };
        value.clone()
    }
}

pub(super) async fn told_within(feed: &mut crate::hub::Notices, within: Duration) -> Told {
    let reach = async {
        loop {
            let notice = std::sync::Arc::unwrap_or_clone(feed.recv().await.unwrap());
            if let HubNotice::Observation(Observation::RepositoryReach { repo, reach, .. }) = notice {
                return Told { repo, observed: reach };
            }
        }
    };
    tokio::time::timeout(within, reach).await.expect("the feed told of no reach")
}

pub(super) async fn told(feed: &mut crate::hub::Notices) -> Told {
    told_within(feed, waiting::LIMIT).await
}
