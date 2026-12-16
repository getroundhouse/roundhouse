use protocol::model::{AgentKind, ModelListKey};

pub(in super::super) fn preflight_key(cli_version: Option<&str>) -> ModelListKey {
    let cli_version = cli_version.map(|v| serde_json::from_value(v.into()).unwrap());
    ModelListKey::Preflight {
        repository: Some("repo-r".into()),
        agent: AgentKind::Codex,
        project: "r".into(),
        provider: "local".into(),
        account: None,
        cli_version,
    }
}
