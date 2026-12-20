use serde::{Deserialize, Serialize};

use crate::model::RepoUrl;

/// `origin`'s first URL, as `git remote get-url origin` gives it under the machine's own config, so the person's
/// `insteadOf` applies but not the git credential's rewriting. Any credential in it is cut out, so the hub is never
/// sent one. Answered with none when there's no `origin`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReadRepoUrl {
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepoUrlReply {
    pub url: Option<RepoUrl>,
}

/// Makes a normal checkout in a folder the person chose. A retry may find the same checkout already there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CloneRepository {
    pub url: RepoUrl,
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InspectRepository {
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepositoryDetails {
    pub url: Option<RepoUrl>,
    pub empty: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InitRepository {
    pub path: String,
    /// Only a folder explicitly picked for initialization may exist already.
    pub existing: bool,
}

/// Give an existing checkout an origin without replacing one or pushing local history.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkRepository {
    pub path: String,
    pub url: RepoUrl,
}

/// Only the worker resolves these to paths under its managed directory.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RemoveProjectClones {
    pub project_id: crate::model::ProjectId,
    /// Older shared clones that no other workspace uses.
    pub legacy: Vec<RepoUrl>,
    /// Storage folders used by this project's Local workers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
}
