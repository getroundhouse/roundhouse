use std::path::Path;

use protocol::client::ApiError;
use protocol::worker::repo_url::Repositories;
use protocol::worker::{
    CloneRepository, InitRepository, InspectRepository, LinkRepository, ReadRepoUrl, RemoveProjectClones, RepoUrlReply,
    RepositoryDetails,
};
use rrpc::{Context, HandlerResult};

use super::service::Service;
use crate::git;

impl Repositories for Service {
    async fn read_url(&self, cx: Context, request: ReadRepoUrl) -> HandlerResult<Result<RepoUrlReply, ApiError>> {
        cx.reply(git::repo_url(self.state.git_environment.without_credential(), Path::new(&request.path)).await)
    }

    async fn inspect(
        &self,
        cx: Context,
        request: InspectRepository,
    ) -> HandlerResult<Result<RepositoryDetails, ApiError>> {
        cx.reply(git::inspect_repository(self.state.git_environment.without_credential(), &request.path).await)
    }

    async fn init(&self, cx: Context, request: InitRepository) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(git::init_repository(&self.state.git_environment.current(), request).await)
    }

    async fn link(&self, cx: Context, request: LinkRepository) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(git::link_repository(&self.state.git_environment.current(), request).await)
    }

    async fn clone_to(&self, cx: Context, request: CloneRepository) -> HandlerResult<Result<RepoUrlReply, ApiError>> {
        let given = self.state.git_environment.current();
        let stopping = self.state.stopping.subscribe();
        cx.reply(git::clone_repository(&given, &request.url, Path::new(&request.path), stopping).await)
    }

    async fn remove_clones(&self, cx: Context, request: RemoveProjectClones) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.state.clones.remove_project(&request).await)
    }
}
