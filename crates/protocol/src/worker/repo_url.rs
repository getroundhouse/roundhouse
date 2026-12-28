use super::workspaces::UNTIL_DONE;
use super::worktree_reads::READ_WITHIN;
use crate::client::ApiError;
use crate::model::RepoUrl;

/// The repositories of a machine, whichever workspace the worker serves.
#[rrpc::service]
pub trait Repositories {
    #[rpc(timeout = READ_WITHIN)]
    fn read_url(request: ReadRepoUrl) -> Query<Result<RepoUrlReply, ApiError>>;

    #[rpc(timeout = READ_WITHIN)]
    fn inspect(request: InspectRepository) -> Query<Result<RepositoryDetails, ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn init(request: InitRepository) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn link(request: LinkRepository) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn clone_to(request: CloneRepository) -> Command<Result<RepoUrlReply, ApiError>>;

    /// Safe to ask again.
    #[rpc(timeout = UNTIL_DONE)]
    fn remove_clones(request: RemoveProjectClones) -> Command<Result<(), ApiError>>;
}

/// `origin`'s first URL, as `git remote get-url origin` gives it under the machine's own config, so the person's
/// `insteadOf` applies but not the git credential's rewriting. Any credential in it is cut out, so the hub is never
/// sent one. Answered with none when there's no `origin`.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadRepoUrl {
    #[n(1)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoUrlReply {
    #[n(1)]
    pub url: Option<RepoUrl>,
}

/// Makes a normal checkout in a folder the person chose. A retry may find the same checkout already there.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloneRepository {
    #[n(1)]
    pub url: RepoUrl,
    #[n(2)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectRepository {
    #[n(1)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryDetails {
    #[n(1)]
    pub url: Option<RepoUrl>,
    #[n(2)]
    pub empty: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitRepository {
    #[n(1)]
    pub path: String,
    /// Only a folder explicitly picked for initialization may exist already.
    #[n(2)]
    pub existing: bool,
}

/// Give an existing checkout an origin without replacing one or pushing local history.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRepository {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub url: RepoUrl,
}

/// Only the worker resolves these to paths under its managed directory.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveProjectClones {
    #[n(1)]
    pub project_id: crate::model::ProjectId,
    /// Older shared clones that no other workspace uses.
    #[n(2)]
    pub legacy: Vec<RepoUrl>,
    /// Storage folders used by this project's Local workers.
    #[n(3)]
    pub folders: Vec<String>,
}
