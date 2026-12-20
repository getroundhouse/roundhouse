use protocol::model::{AgentDescription, AgentKind, AgentSignIn};

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: Some(AgentSignIn::ChatGpt),
        kind: AgentKind::Codex,
        capabilities: super::claims::claims(),
        name: "Codex".into(),
        managed_version: None,
        usage_heading: "Codex usage".into(),
        // Without a hub account, Codex still uses the machine's login.
        login: None,
    }
}
