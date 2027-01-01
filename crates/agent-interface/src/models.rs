use protocol::capability::settings::ModelCatalog;
use protocol::model::{AgentKind, ModelService};

/// How the hub obtains the model catalog for an agent kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// Fixed list shipped with this build.
    Static(ModelCatalog),
    /// Discovered via a direct API (when the login uses it) or an ephemeral preflight worker.
    Discoverable { direct: Option<ModelService> },
}

pub fn model_source(kind: AgentKind) -> Option<ModelSource> {
    match kind {
        AgentKind::Codex => Some(ModelSource::Discoverable { direct: Some(ModelService::OpenAi) }),
        AgentKind::Claude | AgentKind::Antigravity => Some(ModelSource::Discoverable { direct: None }),
        AgentKind::Unknown => None,
    }
}
