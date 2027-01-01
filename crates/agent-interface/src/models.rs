use protocol::capability::settings::ModelCatalog;
use protocol::model::ModelService;

/// How the hub obtains the model catalog for an agent kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// Fixed list shipped with this build.
    Static(ModelCatalog),
    /// Discovered via a direct API (when the login uses it) or an ephemeral preflight worker.
    Discoverable { direct: Option<ModelService> },
}
