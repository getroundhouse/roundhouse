use protocol::model::{AgentDescription, AgentKind};

#[cfg(any(test, feature = "testing"))]
pub(super) const TRIAL_MODEL: &str = "gemini-4-hydrogen";

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind: AgentKind::Antigravity,
        capabilities: super::claims::claims(),
        name: "Antigravity".into(),
        managed_version: None,
        usage_heading: "Antigravity usage".into(),
        // `agy` keeps this machine's login, which Roundhouse never reads.
        login: None,
    }
}
