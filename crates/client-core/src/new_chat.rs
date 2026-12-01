use protocol::capability::settings::Settings;
use protocol::model::{AgentKind, Session};

/// Takes the model and effort of `from` when it runs the same agent. Not plan mode, which belongs to the task at hand.
pub fn new_chat_settings(from: Option<&Session>, agent: AgentKind) -> Settings {
    let same = from.filter(|session| session.agent == agent);
    Settings {
        model: same.map(|session| session.model.clone()),
        effort: same.and_then(|session| session.effort.known()),
        ..Settings::default()
    }
}
