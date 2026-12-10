use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode, admin};
use protocol::fixtures::observed;
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, Rev};

use super::World;

impl World {
    /// Offers `catalog` for `agent` in every repository there is now, on the local provider, as a hub that had asked
    /// would list them.
    pub fn offer_models(&mut self, agent: AgentKind, catalog: &ModelCatalog) {
        let repos: Vec<_> = self.repos.iter().map(|repo| repo.id.clone()).collect();
        for repo in repos {
            let key = ModelListKey { agent, repo, provider: "local".into(), account: None, cli_version: None };
            self.observe(observed::catalog(key.clone(), catalog.clone()));
            self.model_lists.push(ModelList { key, lookup: ModelLookup::Answered, rev: Rev::default() });
        }
    }

    pub(super) fn model_list_for(&self, asked: &admin::ModelsFor) -> Result<ModelList, ApiError> {
        let repo = match &asked.target {
            admin::ModelTarget::Project(repo) => repo.clone(),
            admin::ModelTarget::Workspace(id) => self.workspace_of(id)?,
            admin::ModelTarget::Session(id) => self.workspace_of(&self.session(id)?.workspace_id)?,
        };
        let listed = self.model_lists.iter().find(|list| list.key.agent == asked.agent && list.key.repo == repo);
        listed.cloned().ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "the fake hub offers no models there"))
    }

    fn workspace_of(&self, id: &protocol::model::WorkspaceId) -> Result<protocol::model::RepoId, ApiError> {
        if let Some(workspace) = self.submissions.workspace(id) {
            return Ok(workspace.repo_id);
        }
        let workspace = self.workspaces.iter().find(|workspace| workspace.id == *id);
        workspace
            .map(|workspace| workspace.repo_id.clone())
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such workspace"))
    }
}
