//! A copyable selection keeps aliases distinct from pins. An empty effort segment means
//! the model has no effort control. Each component can itself contain slashes and percent signs.
use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::ModelSelection;

pub(super) fn id(agent: AgentKind, model: &ModelName, effort: Option<&str>, speed: &str) -> String {
    let escape = |s: &str| s.replace('%', "%25").replace('/', "%2F");
    format!("{}/{}/{}/{}", agent.as_str(), escape(model.as_str()), escape(effort.unwrap_or_default()), escape(speed))
}

pub(super) fn read(text: &str) -> Option<ModelSelection> {
    let mut parts = text.split('/');
    let agent = AgentKind::parse(parts.next()?)?;
    let unescape = |s: &str| s.replace("%2F", "/").replace("%25", "%");
    let model = ModelName::try_from(unescape(parts.next()?)).ok()?;
    let effort = Effort::from(unescape(parts.next()?)).known()?;
    let speed = Speed::from(unescape(parts.next()?));
    (id(agent, &model, effort.as_str(), speed.id()?) == text).then_some(ModelSelection { agent, model, effort, speed })
}
