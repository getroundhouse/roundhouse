use protocol::client::account_limits::Heard;
use protocol::model::limits::Limit;
use protocol::model::{
    AccountId, AddressForm, GithubRepositoryId, GithubRepositoryName, Level, Linking, Observation, ObservationKey,
    Observed, OwnPullRequest, OwnPullRequestDetail, OwnPullRequestSaid, OwnSummary, ProjectId, PullRequestDetail,
    Reference, ReferenceAsk, ReferenceSaid, RepoLink, RepoOrigin, RepositoryUnseen, Rev, WorkspaceId,
};

use crate::builder::NOW_MS;
use crate::harness::TestHub;
use crate::runtime;

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    /// Links the repository to GitHub as `example/<its name>`, as GitHub last read it, so a chip names a pull request
    /// in a chat's repository by its number alone. Returns the name.
    pub fn link_to_github(&self, repo: &ProjectId) -> GithubRepositoryName {
        let repo = self.projects().into_iter().find(|listed| listed.id == *repo).unwrap();
        let path = repo.origin.checkout().unwrap_or_default().to_string();
        let said = protocol::fixtures::github_repository_said(&format!("example/{}", repo.name));
        let id = GithubRepositoryId::from(format!("R_{}", repo.name));
        self.update_project(&repo.id, |r| {
            r.origin = RepoOrigin::Linked { path, url: said.https.clone() };
            r.link = Linking::Linked { link: RepoLink::Github { id: id.clone(), by: AddressForm::Https } };
        });
        let named = said.repository.clone();
        self.observe(Observation::GithubRepository {
            id,
            said: Observed::AsOf { value: said, as_of_ms: NOW_MS },
            rev: Rev::new(1),
        });
        named
    }

    /// Publishes `observation` on the hub's real observation cache and broadcasts it to matching subscribers.
    pub fn observe(&self, observation: Observation) {
        let watched = match &observation {
            Observation::WorkspaceLines { workspace_id, lines, .. } => {
                let worker = self.worker(workspace_id);
                // An older reading too, so opening the workspace finds the same.
                if let Observed::Current { value } | Observed::AsOf { value, .. } = lines {
                    worker.set_watched_lines(*value);
                }
                matches!(lines, Observed::Current { .. }) && worker.changes_are_watched()
            }
            Observation::WorkspaceChanges { workspace_id, changes: Observed::Current { value }, .. } => {
                let worker = self.worker(workspace_id);
                worker.set_changes(value.clone());
                worker.changes_are_watched()
            }
            _ => false,
        };
        // Its watch tells the hub. Telling it here too would let a late reading bring back what came before.
        if watched {
            return;
        }
        runtime::block_on(self.hub.seed_observation(observation)).unwrap();
    }

    /// Has the hub keep `limits` as what an agent under `account` last heard.
    pub fn hear_limits(&self, account: impl Into<AccountId>, limits: Vec<Limit>) {
        runtime::block_on(self.hub.seed_limits(account.into(), Some(limits))).unwrap();
    }

    /// Each account's limits, as a client reading them is first told them.
    pub fn limits(&self) -> Heard {
        runtime::block_on(self.hub.limits_listed()).unwrap()
    }

    /// What the hub holds of `key`, as a client following its level is told.
    pub(crate) fn observed(&self, key: &ObservationKey) -> Option<Observation> {
        let listed = runtime::block_on(self.hub.observations_listed(&key.level()?)).unwrap();
        listed.into_iter().find(|observation| observation.key() == *key)
    }

    /// Forgets every observation the hub holds of itself, its workspaces and its chats.
    pub fn clear_observations(&self) {
        let mut levels = vec![Level::Hub];
        for workspace in self.workspaces() {
            levels.push(Level::Workspace { id: workspace.id.clone() });
            let sessions = self.hub.store().list_sessions(&workspace.id).unwrap();
            levels.extend(sessions.into_iter().map(|session| Level::Session { id: session.id }));
        }
        for level in &levels {
            for observation in runtime::block_on(self.hub.observations_listed(level)).unwrap() {
                runtime::block_on(self.hub.seed_observation_removed(observation.key())).unwrap();
            }
        }
    }

    /// Sets `workspace`'s observed pull request (summary and detail).
    pub fn set_pull_request(&self, workspace: &WorkspaceId, own: Option<&OwnPullRequest>) {
        let pr = Observation::WorkspacePullRequest {
            workspace_id: workspace.clone(),
            pull_request: Observed::Current { value: OwnPullRequestSaid { pull_request: own.map(OwnSummary::of) } },
            rev: Rev::default(),
        };
        let detail = Observation::WorkspacePullRequestDetail {
            workspace_id: workspace.clone(),
            detail: Observed::Current {
                value: OwnPullRequestDetail { pull_request: own.map(|p| PullRequestDetail::of(&p.pull_request)) },
            },
            rev: Rev::default(),
        };
        self.observe(pr);
        self.observe(detail);
    }

    /// Marks `workspace`'s repository as unseen on GitHub, and its pull request as not known, unless the hub holds one
    /// it read before.
    pub fn set_repository_unseen(&self, workspace: &WorkspaceId, unseen: RepositoryUnseen) {
        let pull_request = self.observed(&ObservationKey::WorkspacePullRequest { workspace_id: workspace.clone() });
        let holds_one = matches!(
            pull_request,
            Some(Observation::WorkspacePullRequest {
                pull_request: Observed::Current { value: OwnPullRequestSaid { pull_request: Some(_) } }
                    | Observed::AsOf { value: OwnPullRequestSaid { pull_request: Some(_) }, .. },
                ..
            })
        );
        if !holds_one {
            self.observe(Observation::WorkspacePullRequest {
                workspace_id: workspace.clone(),
                pull_request: Observed::NotKnown,
                rev: Rev::default(),
            });
            self.observe(Observation::WorkspacePullRequestDetail {
                workspace_id: workspace.clone(),
                detail: Observed::NotKnown,
                rev: Rev::default(),
            });
        }
        self.observe(Observation::WorkspaceRepositoryUnseen {
            workspace_id: workspace.clone(),
            unseen: Observed::Current { value: Some(unseen) },
            rev: Rev::default(),
        });
    }

    /// Seeds `reference` into both the hub's GitHub summary cache and its `Observation::Reference`.
    pub fn add_reference(&self, reference: Reference) {
        if let Some(ask) = reference.asked() {
            self.seed_reference(ask, Some(reference));
        }
    }

    /// Seeds that GitHub has nothing at `ask`, as the hub says once it has looked.
    pub fn add_missing_reference(&self, ask: ReferenceAsk) {
        self.seed_reference(ask, None);
    }

    fn seed_reference(&self, ask: ReferenceAsk, found: Option<Reference>) {
        let said = ReferenceSaid::of(found.as_ref());
        self.hub.seed_github_cache_summary(&ask.repository, ask.number, found, NOW_MS);
        if let Some(said) = said {
            let said = Observed::Current { value: said };
            self.observe(Observation::Reference { reference: ask, said, rev: Rev::default() });
        }
    }
}
