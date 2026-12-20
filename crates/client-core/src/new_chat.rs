use protocol::capability::settings::Settings;
use protocol::model::{AgentKind, Session};

/// Takes the model and effort of `from` when its picker shows the same agent. Not plan mode, which belongs to the task
/// at hand.
pub fn new_chat_settings(from: Option<&Session>, agent: AgentKind) -> Settings {
    let Some(choice) = from.map(Session::composer_selection).filter(|choice| choice.agent == agent) else {
        return Settings::default();
    };
    Settings {
        model: Some(choice.model),
        effort: choice.effort.known(),
        speed: (!choice.speed.is_standard()).then_some(choice.speed),
        ..Settings::default()
    }
}
