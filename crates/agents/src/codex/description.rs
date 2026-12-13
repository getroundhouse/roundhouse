use protocol::model::{AgentDescription, AgentKind};

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind: AgentKind::Codex,
        // Its models are discovered where a chat would launch, so it names none, nor one a chat starts on.
        capabilities: super::claims::claims(),
        name: "Codex".into(),
        usage_heading: "Codex usage".into(),
        // `codex` keeps this machine's login, which Roundhouse never reads.
        login: None,
    }
}
