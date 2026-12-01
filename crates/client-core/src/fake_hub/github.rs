use std::collections::HashMap;

use protocol::client::github_apps::{GithubAppManifest, GithubAppManifestWrite};
use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList, GithubRepositorySeen};
use protocol::client::{ApiError, ClientResponse, ErrorCode};
use protocol::model::{
    Observation, Observed, OwnPullRequest, OwnPullRequestDetail, OwnPullRequestSaid, OwnSummary, PullRequestDetail,
    Reference, ReferenceAsk, ReferenceRead, ReferenceSaid, RepositoryUnseen, WorkspaceId,
};

use super::revisions::MADE;
use super::serve::{Answer, Outcome, read_only};
use super::world::World;

pub(super) fn gh_login(world: &World) -> Answer {
    match &world.hub_gh_login {
        Some(login) => Ok(Outcome::reply(ClientResponse::GhLogin(login.clone()))),
        None => Err(ApiError::new(ErrorCode::Internal, "a fake hub's world says nothing of gh's login")),
    }
}

pub(super) fn machine_logins(world: &World) -> Answer {
    match &world.machine_logins {
        Some(logins) => Ok(Outcome::reply(ClientResponse::MachineLogins(logins.clone()))),
        None => Err(ApiError::new(ErrorCode::Internal, "a fake hub's world says nothing of its machine's logins")),
    }
}

pub(super) fn connect_gh(world: &World) -> Answer {
    Err(world.gh_connect_refused.clone().unwrap_or_else(|| read_only("connect")))
}

pub(super) fn look_for_installations(world: &World) -> Answer {
    Err(world.app_look_refused.clone().unwrap_or_else(|| read_only("look")))
}

/// Answers with only what the app reads of a manifest, since nothing here posts it to GitHub.
pub(super) fn manifest(GithubAppManifestWrite { name, redirect_url }: GithubAppManifestWrite) -> ClientResponse {
    let manifest = serde_json::json!({"name": name, "redirect_url": redirect_url, "public": false});
    ClientResponse::GithubAppManifest(GithubAppManifest { manifest })
}

pub(super) fn reference(world: &World, ask: &ReferenceAsk) -> ReferenceRead {
    let found = world.github_says.references.iter().find(|reference| reference.asked().as_ref() == Some(ask));
    found.map_or(ReferenceRead::Missing, |reference| ReferenceRead::Found { reference: Box::new(reference.clone()) })
}

#[derive(Default)]
pub struct GithubSays {
    pub pull_requests: HashMap<WorkspaceId, OwnPullRequest>,
    pub unseen: HashMap<WorkspaceId, RepositoryUnseen>,
    pub references: Vec<Reference>,
    pub repositories: RepositoriesSaid,
    /// `None` refuses it as read-only, as every change is.
    pub adding_refused: Option<ApiError>,
}

#[derive(Clone, Debug)]
pub enum RepositoriesSaid {
    Listed(Vec<GithubRepositorySeen>),
    /// Left unanswered, as while a hub is still reading GitHub.
    Reading,
    Failed(&'static str),
}

impl Default for RepositoriesSaid {
    fn default() -> Self {
        RepositoriesSaid::Listed(Vec::new())
    }
}

pub(super) fn add_linked(world: &World) -> Answer {
    Err(world.github_says.adding_refused.clone().unwrap_or_else(|| read_only("add a project")))
}

pub(super) fn repositories_seen(world: &World, asked: &GithubRepositoryList) -> Answer {
    let listed = match &world.github_says.repositories {
        RepositoriesSaid::Listed(listed) => listed,
        RepositoriesSaid::Reading => return Ok(Outcome::Never),
        RepositoriesSaid::Failed(why) => return Err(ApiError::new(ErrorCode::Unavailable, *why)),
    };
    let search = asked.search.trim().to_lowercase();
    let matching = listed.iter().filter(|seen| seen.repository.as_str().to_lowercase().contains(&search));
    let repositories = matching.cloned().collect();
    Ok(Outcome::reply(ClientResponse::GithubRepositories(GithubRepositories { repositories, after: None })))
}

/// One whose repository GitHub showed none of, with no pull request known from before, has none, as not looked for.
pub(super) fn own_observed(world: &World) -> Vec<Observation> {
    let stands = |id: WorkspaceId| {
        let own = world.github_says.pull_requests.get(&id);
        if own.is_none() && world.github_says.unseen.contains_key(&id) {
            return None;
        }
        let value = OwnPullRequestSaid { pull_request: own.map(OwnSummary::of) };
        Some(Observation::WorkspacePullRequest { workspace_id: id, pull_request: current(value), rev: MADE })
    };
    world.workspaces_listed(true).into_iter().filter_map(|workspace| stands(workspace.id)).collect()
}

pub(super) fn workspace_observed(world: &World, id: &WorkspaceId) -> Vec<Observation> {
    let own = world.github_says.pull_requests.get(id);
    let unseen = world.github_says.unseen.get(id).cloned();
    let detail = (own.is_some() || unseen.is_none()).then(|| Observation::WorkspacePullRequestDetail {
        workspace_id: id.clone(),
        detail: current(OwnPullRequestDetail { pull_request: own.map(|own| PullRequestDetail::of(&own.pull_request)) }),
        rev: MADE,
    });
    let unseen = unseen.map(|unseen| Observation::WorkspaceRepositoryUnseen {
        workspace_id: id.clone(),
        unseen: current(Some(unseen)),
        rev: MADE,
    });
    detail.into_iter().chain(unseen).collect()
}

pub(super) fn reference_observed(world: &World, ask: &ReferenceAsk) -> Vec<Observation> {
    let found = world.github_says.references.iter().find(|reference| reference.asked().as_ref() == Some(ask));
    let said = ReferenceSaid::of(found);
    said.map(|said| Observation::Reference { reference: ask.clone(), said: current(said), rev: MADE })
        .into_iter()
        .collect()
}

fn current<T>(value: T) -> Observed<T> {
    Observed::Current { value }
}
