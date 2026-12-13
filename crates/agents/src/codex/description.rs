use protocol::model::{AgentDescription, AgentKind};

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: Some(protocol::model::AgentSignIn::ChatGpt),
        kind: AgentKind::Codex,
        // Its models are discovered where a chat would launch, so it names none, nor one a chat starts on.
        capabilities: super::claims::claims(),
        name: "Codex".into(),
        usage_heading: "Codex usage".into(),
        // Without a hub account, Codex still uses the machine's login.
        login: None,
    }
}
