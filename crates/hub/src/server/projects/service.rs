use std::sync::Arc;

use protocol::client::Outcome;
use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList, RepositoryOwners};
use protocol::client::projects::{ProjectList, ProjectProgress, Projects, Rename, RenameOutcome};
use protocol::client::records::{ProjectAdd, ProjectAddition, ProjectFolder};
use protocol::model::ClientRequestId;
use rrpc::{Change, Context, Error, Feed, HandlerResult, Result};
use tokio::sync::Mutex;

use crate::hub::{Counted, Hub, off_thread};
use crate::server::lists::{List, failure};
use crate::server::rpc::Service;
use crate::store::{Renaming, Scan};

impl Projects for Service {
    async fn github_repositories(
        &self,
        cx: Context,
        request: GithubRepositoryList,
    ) -> HandlerResult<Outcome<GithubRepositories>> {
        let answer = self.read_until(cx.deadline(), self.hub.github_repository_list(request)).await?;
        cx.reply(answer.into())
    }

    async fn repository_owners(&self, cx: Context) -> HandlerResult<Outcome<RepositoryOwners>> {
        let answer = self.read_until(cx.deadline(), self.hub.repository_owners()).await?;
        cx.reply(answer.into())
    }

    async fn add(&self, cx: Context, plan: ProjectAdd) -> HandlerResult<Outcome<ProjectAddition>> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        let _count = Counted::request(&self.hub);
        let answer = self.hub.add_project(plan).await;
        self.access.authorize().map_err(|e| failure(e.code))?;
        cx.reply(answer.into())
    }

    async fn check_folder(&self, cx: Context, path: String) -> HandlerResult<Outcome<ProjectFolder>> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        let answer = self.access.read_until(cx.deadline(), self.hub.check_project_folder(path)).await?;
        cx.reply(answer.into())
    }

    fn cancel_add(&self, cx: Context, id: ClientRequestId) -> impl Future<Output = HandlerResult<bool>> {
        let answer = self
            .access
            .authorize_registered()
            .map_err(|e| failure(e.code))
            .and_then(|()| cx.reply(self.hub.cancel_add(&id)));
        std::future::ready(answer)
    }

    fn progress(
        &self,
        cx: Context,
        id: ClientRequestId,
    ) -> impl Future<Output = Result<Feed<ProjectProgress, ProjectProgress>>> {
        std::future::ready(self.progress_feed(&cx, id))
    }

    async fn rename(&self, cx: Context, request: Rename) -> HandlerResult<RenameOutcome> {
        let count = Counted::request(&self.hub);
        self.access.authorize().map_err(|e| failure(e.code))?;
        let (hub, access, deadline) = (self.hub.clone(), self.access.clone(), cx.deadline());
        let result = off_thread(move || {
            // Shutdown must still see an admitted write while its caller is gone.
            let _count = count;
            hub.rename_on_writer(&access, &request, Some(deadline))
        })
        .await
        .map_err(|e| failure(e.code))?;
        match result {
            Renaming::TimedOut => Err(Error::Timeout),
            Renaming::Applied(_) => cx.reply(RenameOutcome::Renamed),
            Renaming::EmptyName => cx.reply(RenameOutcome::EmptyName),
            Renaming::ControlCharacter => cx.reply(RenameOutcome::ControlCharacter),
            Renaming::ProjectMissing => cx.reply(RenameOutcome::ProjectMissing),
        }
    }

    async fn summaries(&self, cx: Context) -> Result<Feed<ProjectList, ProjectList>> {
        self.list(cx, self.hub.project_changes()).await
    }
}

impl Service {
    fn progress_feed(&self, cx: &Context, id: ClientRequestId) -> Result<Feed<ProjectProgress, ProjectProgress>> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        // The subscription can arrive before the add, on another stream.
        let waiting = self.hub.addition_changes();
        let initial = self.hub.project_progress(&id);
        let feed = Feed::new(initial.clone(), 0);
        if !cx.watching() {
            return Ok(feed);
        }
        let following = Arc::new(Mutex::new((waiting, initial)));
        let (hub, access) = (self.hub.clone(), self.access.clone());
        let mut through = 0;
        Ok(feed.follow(move || {
            let (following, hub, id, access) = (following.clone(), hub.clone(), id.clone(), access.clone());
            through += 1;
            async move {
                let mut state = following.lock().await;
                loop {
                    state.0.changed().await.map_err(|_| Error::Disconnected)?;
                    access.authorize_registered().map_err(|e| failure(e.code))?;
                    let value = hub.project_progress(&id);
                    if value != state.1 {
                        state.1 = value.clone();
                        return Ok(Change::Value { value, through });
                    }
                }
            }
        }))
    }
}

impl List for ProjectList {
    type Change = Self;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        let list = hub.blocking(move |store| store.project_summaries(&scan)).await.map_err(|e| failure(e.code))?;
        Ok((list, None))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self.projects != next.projects).then(|| next.clone())
    }
}
