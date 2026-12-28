use protocol::worker::repo_url::RepositoriesClient;
use protocol::worker::{
    CloneRepository, InitRepository, InspectRepository, LinkRepository, ReadRepoUrl, RemoveProjectClones, RepoUrlReply,
    RepositoryDetails,
};

use super::worker_calls;

worker_calls!(RepositoriesClient {
    ReadRepoUrl => read_url -> RepoUrlReply,
    InspectRepository => inspect -> RepositoryDetails,
    InitRepository => init -> (),
    LinkRepository => link -> (),
    CloneRepository => clone_to -> RepoUrlReply,
    RemoveProjectClones => remove_clones -> (),
});
